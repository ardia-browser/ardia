import { SAME_VISIT_TOLERANCE_MS, type HiddenHistory, type HistoryEntry, type HistoryVisitInput } from "./historyTimeline.ts";

export type FeedVisit = HistoryVisitInput & { id: number; profileSyncId: string | null };

export type VisitCursor = { visitedAt: number; id: number };

export type ReadVisits = (before: VisitCursor | null, limit: number) => Promise<readonly FeedVisit[]>;

export type HistoryFeedSource = {
  read: ReadVisits;
  synced: readonly HistoryVisitInput[];
  hidden: HiddenHistory;
  belongs: (profileSyncId: string | null) => boolean;
};

export type HistoryFeed = {
  entries(): readonly HistoryEntry[];
  exhausted(): boolean;
  fill(atLeast: number): Promise<readonly HistoryEntry[]>;
  remove(url: string): ReadonlySet<string | null>;
};

export const FEED_PAGE_VISITS = 500;

export const newestFirst = (a: HistoryEntry, b: HistoryEntry) => (a.visitedAt === b.visitedAt ? (a.url < b.url ? -1 : a.url > b.url ? 1 : 0) : b.visitedAt - a.visitedAt);

const visible = (visit: HistoryVisitInput, hidden: HiddenHistory) => {
  const cutoff = hidden[visit.url];
  return cutoff === undefined || visit.visitedAt > cutoff + SAME_VISIT_TOLERANCE_MS;
};

function merged(local: HistoryVisitInput | undefined, synced: HistoryVisitInput | undefined): HistoryEntry {
  if (local && (!synced || synced.visitedAt <= local.visitedAt + SAME_VISIT_TOLERANCE_MS)) return { url: local.url, title: local.title || synced?.title || "", visitedAt: local.visitedAt, source: "thisDevice" };
  const other = synced!;
  return { url: other.url, title: other.title || local?.title || "", visitedAt: other.visitedAt, source: "otherDevice" };
}

export function createHistoryFeed(source: HistoryFeedSource, pageVisits: number = FEED_PAGE_VISITS): HistoryFeed {
  const synced = new Map<string, HistoryVisitInput>();
  for (const visit of source.synced) {
    if (!visible(visit, source.hidden)) continue;
    const known = synced.get(visit.url);
    if (!known || visit.visitedAt > known.visitedAt) synced.set(visit.url, visit);
  }
  const syncedOrder = [...synced.values()].sort((a, b) => b.visitedAt - a.visitedAt);
  const local = new Map<string, HistoryVisitInput>();
  const spaces = new Map<string, Set<string | null>>();
  const waiting = new Set<string>();
  const shownAt = new Map<string, number>();
  const removed = new Set<string>();
  let shown: HistoryEntry[] = [];
  let syncedNext = 0;
  let cursor: VisitCursor | null = null;
  let done = false;
  let reading: Promise<void> | null = null;

  const frontier = () => (done ? -Infinity : (cursor?.visitedAt ?? Infinity) + SAME_VISIT_TOLERANCE_MS);

  const retitle = (url: string) => {
    const at = shownAt.get(url);
    if (at === undefined) return;
    const title = merged(local.get(url), synced.get(url)).title;
    if (title === shown[at]!.title) return;
    shown = shown.slice();
    shown[at] = { ...shown[at]!, title };
  };

  const take = (visit: FeedVisit) => {
    if (!source.belongs(visit.profileSyncId)) return;
    const ids = spaces.get(visit.url) ?? new Set<string | null>();
    ids.add(visit.profileSyncId);
    spaces.set(visit.url, ids);
    if (removed.has(visit.url) || !visible(visit, source.hidden)) return;
    const known = local.get(visit.url);
    if (known) {
      if (known.title || !visit.title) return;
      local.set(visit.url, { ...known, title: visit.title });
      retitle(visit.url);
      return;
    }
    local.set(visit.url, { url: visit.url, title: visit.title, visitedAt: visit.visitedAt });
    if (shownAt.has(visit.url)) retitle(visit.url);
    else waiting.add(visit.url);
  };

  const settle = () => {
    const edge = frontier();
    const batch: HistoryEntry[] = [];
    for (const url of waiting) {
      const entry = merged(local.get(url), synced.get(url));
      if (entry.visitedAt <= edge) continue;
      waiting.delete(url);
      batch.push(entry);
    }
    while (syncedNext < syncedOrder.length && syncedOrder[syncedNext]!.visitedAt > edge) {
      const visit = syncedOrder[syncedNext++]!;
      if (removed.has(visit.url) || shownAt.has(visit.url) || local.has(visit.url)) continue;
      batch.push(merged(undefined, visit));
    }
    if (!batch.length) return;
    batch.sort(newestFirst);
    const start = shown.length;
    batch.forEach((entry, index) => shownAt.set(entry.url, start + index));
    shown = [...shown, ...batch];
  };

  const readPage = async () => {
    const rows = await source.read(cursor, pageVisits);
    for (const row of rows) take(row);
    const last = rows[rows.length - 1];
    if (last) cursor = { visitedAt: last.visitedAt, id: last.id };
    if (rows.length < pageVisits) done = true;
    settle();
  };

  const fill = async (atLeast: number) => {
    while (!done && shown.length < atLeast) {
      reading ??= readPage().finally(() => {
        reading = null;
      });
      await reading;
    }
    return shown;
  };

  return {
    entries: () => shown,
    exhausted: () => done,
    fill,
    remove(url) {
      removed.add(url);
      local.delete(url);
      waiting.delete(url);
      if (shownAt.has(url)) {
        shown = shown.filter((entry) => entry.url !== url);
        shownAt.clear();
        shown.forEach((entry, index) => shownAt.set(entry.url, index));
      }
      return spaces.get(url) ?? new Set();
    },
  };
}
