import { clampText, LONGEST_TITLE } from "../../lib/inputLimits.ts";
import type { SyncedReadingListItem } from "../../platform/sync.ts";
import type { ReadingListRow } from "../store/browserDatabase.ts";

export const MAX_READING_LIST_URL_CHARS = 2_048;

export type ReadingListItem = {
  url: string;
  title: string;
  addedAt: number;
  readAt: number | null;
};

export type ReadingListSection = {
  id: "unread" | "read";
  title: string;
  items: readonly ReadingListItem[];
};

const words = (query: string) => query.toLowerCase().split(/\s+/).filter(Boolean);

const byAddedNewest = (a: ReadingListItem, b: ReadingListItem) =>
  b.addedAt - a.addedAt || (a.url < b.url ? -1 : a.url > b.url ? 1 : 0);

export function visibleReadingList(rows: readonly ReadingListRow[]): ReadingListItem[] {
  return rows
    .filter((row) => row.syncState !== "pendingDelete")
    .map(({ url, title, addedAt, readAt }) => ({ url, title, addedAt, readAt }))
    .sort(byAddedNewest);
}

export function readingListSections(items: readonly ReadingListItem[]): ReadingListSection[] {
  const sorted = [...items].sort(byAddedNewest);
  const unread = sorted.filter((item) => item.readAt === null);
  const read = sorted.filter((item) => item.readAt !== null);
  const sections: ReadingListSection[] = [];
  if (unread.length) sections.push({ id: "unread", title: "Unread", items: unread });
  if (read.length) sections.push({ id: "read", title: "Read", items: read });
  return sections;
}

export function readingListMatches(items: readonly ReadingListItem[], query: string): ReadingListItem[] {
  const needles = words(query);
  if (!needles.length) return [...items].sort(byAddedNewest);
  return items
    .filter((item) => {
      const haystack = `${item.title} ${item.url}`.toLowerCase();
      return needles.every((needle) => haystack.includes(needle));
    })
    .sort(byAddedNewest);
}

export type ReadingListReconcilePlan = {
  upsert: ReadingListRow[];
  remove: string[];
  push: ReadingListRow[];
  pushDelete: string[];
};

const syncedRow = (remote: SyncedReadingListItem, profileScope: string): ReadingListRow => ({
  url: remote.url,
  profileScope,
  title: clampText(remote.title, LONGEST_TITLE),
  addedAt: remote.addedAt,
  readAt: remote.readAt,
  syncState: "synced",
});

const sameValues = (row: ReadingListRow, remote: SyncedReadingListItem) =>
  row.title === clampText(remote.title, LONGEST_TITLE) && row.addedAt === remote.addedAt && row.readAt === remote.readAt;

const sameSynced = (row: ReadingListRow, remote: SyncedReadingListItem) =>
  row.syncState === "synced" && sameValues(row, remote);

export function reconcileReadingList(
  localRows: readonly ReadingListRow[],
  syncedItems: readonly SyncedReadingListItem[],
  profileScope: string,
  inFlight: ReadonlySet<string>,
  settled: ReadonlySet<string> = new Set(),
): ReadingListReconcilePlan {
  const remoteByUrl = new Map(syncedItems.map((item) => [item.url, item]));
  const localByUrl = new Map(localRows.map((row) => [row.url, row]));
  const upsert: ReadingListRow[] = [];
  const remove: string[] = [];
  const push: ReadingListRow[] = [];
  const pushDelete: string[] = [];

  for (const row of localRows) {
    const remote = remoteByUrl.get(row.url);
    const busy = inFlight.has(row.url);
    const handedOff = settled.has(row.url);
    if (row.syncState === "local") {
      if (remote) {
        upsert.push(syncedRow(remote, profileScope));
      } else if (!busy) {
        push.push(row);
      }
      continue;
    }
    if (row.syncState === "pendingSave") {
      if (busy) continue;
      if (handedOff) {
        if (remote) upsert.push(syncedRow(remote, profileScope));
        else remove.push(row.url);
      } else if (remote && sameValues(row, remote)) {
        upsert.push(syncedRow(remote, profileScope));
      } else {
        push.push(row);
      }
      continue;
    }
    if (row.syncState === "pendingDelete") {
      if (busy) continue;
      if (!remote) {
        remove.push(row.url);
      } else if (handedOff) {
        upsert.push(syncedRow(remote, profileScope));
      } else {
        pushDelete.push(row.url);
      }
      continue;
    }
    if (!remote) {
      remove.push(row.url);
    } else if (!sameSynced(row, remote)) {
      upsert.push(syncedRow(remote, profileScope));
    }
  }

  for (const remote of syncedItems) {
    if (!localByUrl.has(remote.url)) {
      upsert.push(syncedRow(remote, profileScope));
    }
  }

  return { upsert, remove, push, pushDelete };
}
