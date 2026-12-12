import { visible } from "../scope.ts";
import type { Adapter, ScopeState } from "../scopeState.ts";
import { isWebUrl, type ReadingListOp, type ReadingListValue } from "./adapters.ts";
import { fromLegacy } from "./legacy.ts";
import { loaded, save } from "./state.ts";
import { dataOwner, liveProfiles } from "./view.ts";

export const MAX_READING_LIST_ITEMS = 2_000;
export const MAX_READING_LIST_URL_CHARS = 2_048;

export type ViewReadingListItem = { url: string; title: string; addedAt: number; readAt: number | null };

const str = (v: unknown, fallback = "") => (typeof v === "string" ? v : fallback);
const isReadingListUrl = (url: string) => isWebUrl(url) && url.trim() === url && [...url].length <= MAX_READING_LIST_URL_CHARS;
const sameValue = (a: unknown, b: ReadingListValue) => {
  if (!a || typeof a !== "object") return false;
  const record = a as Record<string, unknown>;
  return record.t === b.t && record.a === b.a && (record.r ?? null) === b.r;
};
const profileScope = (syncId: string) => `p:${syncId}`;
const refused = { saved: false, refused: true } as const;

export function dropReadingList(list: ReadingListOp[], scope: string, urls: Set<string>): ReadingListOp[] {
  return urls.size ? list.filter((x) => x.scope !== scope || !urls.has(x.url)) : list;
}

export function readingListItems(scope: ScopeState | undefined, pending: readonly ReadingListOp[] = [], scopeName?: string): ViewReadingListItem[] {
  const byUrl = new Map<string, ViewReadingListItem>();
  if (scope) {
    for (const [k, v] of visible(scope, "rl:")) {
      const item = v as ReadingListValue;
      const url = fromLegacy(k.slice(3));
      if (!item || typeof item !== "object" || !isReadingListUrl(url)) continue;
      const addedAt = typeof item.a === "number" && Number.isFinite(item.a) ? item.a : 0;
      const readAt = typeof item.r === "number" && Number.isFinite(item.r) ? item.r : null;
      byUrl.set(url, { url, title: str(item.t), addedAt, readAt });
    }
  }
  if (scopeName) {
    for (const op of pending) {
      if (op.scope !== scopeName) continue;
      if (op.op === "remove") {
        byUrl.delete(op.url);
      } else if (isReadingListUrl(op.url)) {
        const addedAt = typeof op.value.a === "number" && Number.isFinite(op.value.a) ? op.value.a : 0;
        const readAt = typeof op.value.r === "number" && Number.isFinite(op.value.r) ? op.value.r : null;
        byUrl.set(op.url, { url: op.url, title: str(op.value.t), addedAt, readAt });
      }
    }
  }
  return [...byUrl.values()]
    .sort((a, z) => z.addedAt - a.addedAt || (a.url < z.url ? -1 : a.url > z.url ? 1 : 0))
    .slice(0, MAX_READING_LIST_ITEMS);
}

type ReadingListContext = {
  scope: string;
  ops: () => ReadingListOp[];
  drop: (scope: string, urls: Set<string>) => void;
};

export function readingListAdapter(ctx: ReadingListContext): Adapter {
  return {
    prefix: "rl:",
    extract: (base, _queued, _now, _known, remote) => {
      const ops = ctx.ops().filter((o) => o.scope === ctx.scope);
      if (!ops.length) return { values: new Map(), ignore: () => true };
      const values = new Map<string, unknown>();
      const deletes = new Set<string>();
      const settled = new Set<string>();
      for (const o of ops) {
        const key = `rl:${o.url}`;
        if (o.op === "save") {
          if (!isReadingListUrl(o.url)) {
            settled.add(o.url);
            continue;
          }
          const record = remote(key);
          if (record !== null && record !== undefined && sameValue(record, o.value)) {
            settled.add(o.url);
            continue;
          }
          values.set(key, o.value);
        } else {
          if (remote(key) === null || remote(key) === undefined || base(key) === undefined) {
            settled.add(o.url);
            continue;
          }
          deletes.add(key);
        }
      }
      for (const k of deletes) values.delete(k);
      if (settled.size) ctx.drop(ctx.scope, settled);
      return {
        values,
        republish: (k) => values.has(k),
        ignore: (k) => !values.has(k) && !deletes.has(k),
        published: (keys) => ctx.drop(ctx.scope, new Set([...keys].map((k) => k.slice(3)))),
      };
    },
    apply: () => true,
  };
}

export function companionSaveReadingListItem(input: { profile: string; u: string; t: string; a: number; r?: number | null }) {
  const c = loaded();
  if (!liveProfiles(c.scopes.app).has(input.profile) || typeof input.u !== "string" || !isReadingListUrl(input.u)) return refused;
  const scope = profileScope(dataOwner(c.scopes.app, input.profile));
  const previous = c.readingList;
  const list = (previous ?? []).filter((o) => !(o.scope === scope && o.url === input.u));
  const addedAt = typeof input.a === "number" && Number.isFinite(input.a) ? input.a : Date.now();
  const readAt = typeof input.r === "number" && Number.isFinite(input.r) ? input.r : null;
  list.push({ scope, op: "save", url: input.u, value: { t: typeof input.t === "string" ? input.t : "", a: addedAt, r: readAt } });
  c.readingList = list;
  try {
    const saved = save(true);
    if (!saved) c.readingList = previous;
    return { saved };
  } catch (error) {
    c.readingList = previous;
    throw error;
  }
}

export function companionRemoveReadingListItem(input: { profile: string; u: string }) {
  const c = loaded();
  if (!liveProfiles(c.scopes.app).has(input.profile) || typeof input.u !== "string" || !isReadingListUrl(input.u)) return refused;
  const scope = profileScope(dataOwner(c.scopes.app, input.profile));
  const previous = c.readingList;
  const list = (previous ?? []).filter((o) => !(o.scope === scope && o.url === input.u));
  list.push({ scope, op: "remove", url: input.u });
  c.readingList = list;
  try {
    const saved = save(true);
    if (!saved) c.readingList = previous;
    return { saved };
  } catch (error) {
    c.readingList = previous;
    throw error;
  }
}
