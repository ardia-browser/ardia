import * as Y from "yjs";
import { blocksOf } from "../../shared/model";
import { reviewOf, type ReviewItem } from "../../shared/importReview";
import { bodyPrint, EMPTY_BODY, printOf, stableJson } from "./rebase";

const IMPORTED = "imported";

export { REVIEW_KEY, listReview, makesCycle, resolveReview, reviewOf, type ReviewChoice, type ReviewItem, type ResolveHost } from "../../shared/importReview";

export type Incoming = { fields: Record<string, unknown>; props: Record<string, unknown>; body: string; bodyUpdate: () => Uint8Array };

export type Decision = "create" | "apply" | "leave" | "conflict";

function importedOf(entry: Y.Map<unknown>, create: boolean): Y.Map<unknown> | null {
  const found = entry.get(IMPORTED);
  if (found instanceof Y.Map) return found;
  if (!create) return null;
  const made = new Y.Map<unknown>();
  entry.set(IMPORTED, made);
  return made;
}

const read = (entry: Y.Map<unknown>, key: string) => {
  const value = importedOf(entry, false)?.get(key);
  return typeof value === "string" ? value : undefined;
};

const write = (entry: Y.Map<unknown>, key: string, value: string) => {
  const map = importedOf(entry, true)!;
  if (map.get(key) !== value) map.set(key, value);
};

const TRASHED_BY_IMPORT = "trashed";

export function trashByImport(tree: Y.Doc, entry: Y.Map<unknown>, by: string, now: number): boolean {
  if (entry.get("deleted") === true || Number(entry.get("archivedAt") ?? 0) > 0) return false;
  tree.transact(() => {
    entry.set("archivedAt", now);
    entry.set("updatedAt", now);
    entry.set("updatedBy", by);
    write(entry, TRASHED_BY_IMPORT, String(now));
  });
  return true;
}

export function untrashIfImportTrashed(tree: Y.Doc, entry: Y.Map<unknown>): boolean {
  const at = Number(entry.get("archivedAt") ?? 0);
  if (!(at > 0) || entry.get("deleted") === true || read(entry, TRASHED_BY_IMPORT) !== String(at)) return false;
  tree.transact(() => {
    entry.set("archivedAt", 0);
    importedOf(entry, false)?.delete(TRASHED_BY_IMPORT);
  });
  return true;
}

export const valuePrint = (value: unknown) => printOf(stableJson(value ?? null));

type Prints = Record<string, string>;

function printsOf(fields: Record<string, unknown>, props: Record<string, unknown>, body: string): Prints {
  const out: Prints = { b: body };
  for (const [k, v] of Object.entries(fields)) out[`f:${k}`] = valuePrint(v);
  for (const [k, v] of Object.entries(props)) out[`p:${k}`] = valuePrint(v);
  return out;
}

function parsePrints(raw: string | undefined): Prints | null {
  if (!raw) return null;
  try {
    const value = JSON.parse(raw) as unknown;
    return value && typeof value === "object" && !Array.isArray(value) ? (value as Prints) : null;
  } catch {
    return null;
  }
}

export function localState(entry: Y.Map<unknown>, keys: { fields: Record<string, unknown>; props: string[] }, doc: Y.Doc | null) {
  const props = entry.get("props");
  const fields: Record<string, unknown> = {};
  for (const [key, fallback] of Object.entries(keys.fields)) fields[key] = entry.get(key) ?? fallback;
  const values: Record<string, unknown> = {};
  for (const id of keys.props) values[id] = props instanceof Y.Map && props.has(id) ? props.get(id) : null;
  const fragment = doc ? blocksOf(doc) : null;
  return { fields, props: values, body: fragment && fragment.length ? bodyPrint(fragment) : EMPTY_BODY };
}

function randomVersion(): string {
  const bytes = new Uint8Array(6);
  globalThis.crypto.getRandomValues(bytes);
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export class Reimport {
  readonly conflicts: ReviewItem[] = [];
  readonly removed: ReviewItem[] = [];
  readonly version = randomVersion();
  private readonly born = new Set<string>();

  constructor(
    private readonly tree: Y.Doc,
    private readonly source: string,
    private readonly now: number,
  ) {}

  created(page: string) {
    this.born.add(page);
  }

  isNew(page: string) {
    return this.born.has(page);
  }

  decide(page: string, entry: Y.Map<unknown>, incoming: Incoming, doc: Y.Doc | null, defaults: Record<string, unknown>): Decision {
    if (this.born.has(page)) return "create";
    const mine = printsOf(incoming.fields, incoming.props, incoming.body);
    const stored = parsePrints(read(entry, "fpmap"));
    const fieldKeys = new Set([...Object.keys(incoming.fields), ...Object.keys(stored ?? {}).filter((k) => k.startsWith("f:")).map((k) => k.slice(2))]);
    const propKeys = new Set([...Object.keys(incoming.props), ...Object.keys(stored ?? {}).filter((k) => k.startsWith("p:")).map((k) => k.slice(2))]);
    const here = localState(entry, { fields: Object.fromEntries([...fieldKeys].map((k) => [k, defaults[k] ?? null])), props: [...propKeys] }, doc);
    const local = printsOf(here.fields, here.props, here.body);
    if (Object.keys(mine).every((k) => local[k] === mine[k])) {
      this.seen(entry, mine);
      this.dropStale(`page:${page}`);
      return "leave";
    }
    if (!stored) {
      this.conflict(page, entry, incoming, mine);
      return "conflict";
    }
    const shared = Object.keys(mine).filter((k) => k in stored);
    const notionChanged = shared.some((k) => mine[k] !== stored[k]);
    const localChanged = shared.some((k) => local[k] !== stored[k]);
    if (!notionChanged) {
      this.dropStale(`page:${page}`);
      const added = Object.keys(mine).some((k) => !(k in stored) && local[k] !== mine[k]);
      return added && !localChanged ? "apply" : "leave";
    }
    if (!localChanged) {
      this.dropStale(`page:${page}`);
      return "apply";
    }
    this.conflict(page, entry, incoming, mine);
    return "conflict";
  }

  applied(entry: Y.Map<unknown>, incoming: Incoming) {
    this.seen(entry, printsOf(incoming.fields, incoming.props, incoming.body));
  }

  private seen(entry: Y.Map<unknown>, prints: Prints) {
    this.tree.transact(() => write(entry, "fpmap", stableJson(prints)));
  }

  hold(page: string, entry: Y.Map<unknown>, incoming: Incoming) {
    this.conflict(page, entry, incoming, printsOf(incoming.fields, incoming.props, incoming.body));
  }

  dropStale(id: string) {
    const item = reviewOf(this.tree).get(id);
    if (item instanceof Y.Map && item.get("version") !== this.version) this.tree.transact(() => reviewOf(this.tree).delete(id));
  }

  private conflict(page: string, entry: Y.Map<unknown>, incoming: Incoming, prints: Prints) {
    const id = `page:${page}`;
    const item = new Y.Map<unknown>();
    item.set("kind", "page");
    item.set("page", page);
    item.set("title", String(incoming.fields.title ?? entry.get("title") ?? ""));
    item.set("at", this.now);
    item.set("source", this.source);
    item.set("version", this.version);
    item.set("fields", incoming.fields);
    item.set("props", incoming.props);
    item.set("body", incoming.bodyUpdate());
    item.set("fpmap", stableJson(prints));
    this.tree.transact(() => reviewOf(this.tree).set(id, item));
    this.conflicts.push({ id, kind: "page", page, title: String(item.get("title")), at: this.now, source: this.source, version: this.version });
  }

  column(page: string, column: string, entry: Y.Map<unknown>, current: unknown, incoming: unknown, apply: () => void, options: { key?: string; patch?: boolean } = {}) {
    const key = options.key ?? `col:${column}`;
    const incomingPrint = printOf(stableJson(incoming ?? null));
    const localPrint = printOf(stableJson(current ?? null));
    const stored = read(entry, key);
    if (current === null || current === undefined) {
      if (stored !== undefined) return;
      apply();
      this.dropStale(`column:${page}:${column}`);
      return this.tree.transact(() => write(entry, key, incomingPrint));
    }
    const id = `column:${page}:${column}`;
    if (localPrint === incomingPrint) {
      this.dropStale(id);
      return this.tree.transact(() => write(entry, key, incomingPrint));
    }
    if (stored === incomingPrint) return this.dropStale(id);
    if (stored === localPrint) {
      apply();
      this.dropStale(id);
      return this.tree.transact(() => write(entry, key, incomingPrint));
    }
    const item = new Y.Map<unknown>();
    item.set("kind", "column");
    item.set("page", page);
    item.set("column", column);
    item.set("title", String((incoming as { name?: unknown } | null)?.name ?? column));
    item.set("at", this.now);
    item.set("source", this.source);
    item.set("config", incoming);
    item.set("version", this.version);
    item.set("fp", incomingPrint);
    item.set("key", key);
    if (options.patch) item.set("patch", true);
    this.tree.transact(() => reviewOf(this.tree).set(id, item));
    this.conflicts.push({ id, kind: "column", page, column, title: String(item.get("title")), at: this.now, source: this.source, version: this.version });
  }

  seenOnly(entry: Y.Map<unknown>, key: string, incoming: unknown) {
    const print = printOf(stableJson(incoming ?? null));
    this.tree.transact(() => write(entry, key, print));
  }

  untouched(entry: Y.Map<unknown>, key: string, current: unknown): boolean {
    const stored = read(entry, key);
    return stored === undefined ? current === null || current === undefined : stored === printOf(stableJson(current ?? null));
  }

  goneFromNotion(page: string, entry: Y.Map<unknown>) {
    if (read(entry, "kept") === "1") return;
    const id = `removed:${page}`;
    if (reviewOf(this.tree).has(id)) return;
    const item = new Y.Map<unknown>();
    item.set("version", this.version);
    item.set("kind", "removed");
    item.set("page", page);
    item.set("title", String(entry.get("title") ?? ""));
    item.set("at", this.now);
    item.set("source", this.source);
    this.tree.transact(() => reviewOf(this.tree).set(id, item));
    this.removed.push({ id, kind: "removed", page, title: String(item.get("title")), at: this.now, source: this.source, version: this.version });
  }

  back(page: string, entry: Y.Map<unknown>) {
    this.tree.transact(() => {
      reviewOf(this.tree).delete(`removed:${page}`);
      if (read(entry, "kept") === "1") write(entry, "kept", "0");
    });
  }

  parentPrint(entry: Y.Map<unknown>): string | undefined {
    return parsePrints(read(entry, "fpmap"))?.["f:parent"];
  }

  marked(entry: Y.Map<unknown>, key: string): string | undefined {
    return read(entry, `k:${key}`);
  }

  mark(entry: Y.Map<unknown>, key: string, value: string) {
    this.tree.transact(() => write(entry, `k:${key}`, value));
  }

  markedKeys(entry: Y.Map<unknown>, prefix: string): Map<string, string> {
    const out = new Map<string, string>();
    importedOf(entry, false)?.forEach((v, k) => {
      if (k.startsWith(`k:${prefix}`) && typeof v === "string") out.set(k.slice(2 + prefix.length), v);
    });
    return out;
  }

  knows(entry: Y.Map<unknown>, key: string): boolean {
    return read(entry, key) !== undefined;
  }

  remember(entry: Y.Map<unknown>, key: string, value: unknown) {
    this.seenOnly(entry, key, value);
  }
}

