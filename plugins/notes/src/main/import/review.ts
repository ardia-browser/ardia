import * as Y from "yjs";
import { blocksOf } from "../../shared/model";
import { reviewOf, type ReviewItem } from "../../shared/importReview";
import { bodyPrint, EMPTY_BODY, printOf, stableJson } from "./rebase";

const IMPORTED = "imported";

export { REVIEW_KEY, listReview, resolveReview, reviewOf, type ReviewChoice, type ReviewItem, type ResolveHost } from "../../shared/importReview";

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

const fingerprint = (fields: Record<string, unknown>, props: Record<string, unknown>, body: string) => printOf(stableJson({ fields, props, body }));

export function localState(entry: Y.Map<unknown>, keys: { fields: Record<string, unknown>; props: string[] }, doc: Y.Doc | null) {
  const props = entry.get("props");
  const fields: Record<string, unknown> = {};
  for (const [key, fallback] of Object.entries(keys.fields)) fields[key] = entry.get(key) ?? fallback;
  const values: Record<string, unknown> = {};
  for (const id of keys.props) values[id] = props instanceof Y.Map && props.has(id) ? props.get(id) : null;
  const fragment = doc ? blocksOf(doc) : null;
  return { fields, props: values, body: fragment && fragment.length ? bodyPrint(fragment) : EMPTY_BODY };
}

export class Reimport {
  readonly conflicts: ReviewItem[] = [];
  readonly removed: ReviewItem[] = [];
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
    const keys = Object.keys(incoming.props).sort();
    const incomingPrint = fingerprint(incoming.fields, incoming.props, incoming.body);
    const fieldDefaults = Object.fromEntries(Object.keys(incoming.fields).map((k) => [k, defaults[k] ?? null]));
    const alike = localState(entry, { fields: fieldDefaults, props: keys }, doc);
    if (fingerprint(alike.fields, alike.props, alike.body) === incomingPrint) {
      this.seen(entry, incomingPrint, keys);
      return "leave";
    }
    const stored = read(entry, "fp");
    if (stored === undefined) {
      this.conflict(page, entry, incoming, "page");
      return "conflict";
    }
    if (incomingPrint === stored) return "leave";
    const was = localState(entry, { fields: fieldDefaults, props: parseKeys(read(entry, "fpkeys")) }, doc);
    if (fingerprint(was.fields, was.props, was.body) === stored) return "apply";
    this.conflict(page, entry, incoming, "page");
    return "conflict";
  }

  applied(entry: Y.Map<unknown>, incoming: Incoming) {
    this.seen(entry, fingerprint(incoming.fields, incoming.props, incoming.body), Object.keys(incoming.props).sort());
  }

  private seen(entry: Y.Map<unknown>, print: string, keys: string[]) {
    this.tree.transact(() => {
      write(entry, "fp", print);
      write(entry, "fpkeys", JSON.stringify(keys));
    });
  }

  private conflict(page: string, entry: Y.Map<unknown>, incoming: Incoming, kind: "page") {
    const id = `${kind}:${page}`;
    const item = new Y.Map<unknown>();
    item.set("kind", kind);
    item.set("page", page);
    item.set("title", String(incoming.fields.title ?? entry.get("title") ?? ""));
    item.set("at", this.now);
    item.set("source", this.source);
    item.set("fields", incoming.fields);
    item.set("props", incoming.props);
    item.set("body", incoming.bodyUpdate());
    item.set("fp", fingerprint(incoming.fields, incoming.props, incoming.body));
    item.set("fpkeys", JSON.stringify(Object.keys(incoming.props).sort()));
    this.tree.transact(() => reviewOf(this.tree).set(id, item));
    this.conflicts.push({ id, kind, page, title: String(item.get("title")), at: this.now, source: this.source });
  }

  column(page: string, column: string, entry: Y.Map<unknown>, current: unknown, incoming: unknown, apply: () => void, options: { key?: string; patch?: boolean } = {}) {
    const key = options.key ?? `col:${column}`;
    const incomingPrint = printOf(stableJson(incoming ?? null));
    const localPrint = printOf(stableJson(current ?? null));
    const stored = read(entry, key);
    if (current === null || current === undefined) {
      if (stored !== undefined) return;
      apply();
      return this.tree.transact(() => write(entry, key, incomingPrint));
    }
    if (localPrint === incomingPrint) return this.tree.transact(() => write(entry, key, incomingPrint));
    if (stored === incomingPrint) return;
    if (stored === localPrint) {
      apply();
      return this.tree.transact(() => write(entry, key, incomingPrint));
    }
    const id = `column:${page}:${column}`;
    if (reviewOf(this.tree).has(id)) return;
    const item = new Y.Map<unknown>();
    item.set("kind", "column");
    item.set("page", page);
    item.set("column", column);
    item.set("title", String((incoming as { name?: unknown } | null)?.name ?? column));
    item.set("at", this.now);
    item.set("source", this.source);
    item.set("config", incoming);
    item.set("fp", incomingPrint);
    item.set("key", key);
    if (options.patch) item.set("patch", true);
    this.tree.transact(() => reviewOf(this.tree).set(id, item));
    this.conflicts.push({ id, kind: "column", page, column, title: String(item.get("title")), at: this.now, source: this.source });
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
    item.set("kind", "removed");
    item.set("page", page);
    item.set("title", String(entry.get("title") ?? ""));
    item.set("at", this.now);
    item.set("source", this.source);
    this.tree.transact(() => reviewOf(this.tree).set(id, item));
    this.removed.push({ id, kind: "removed", page, title: String(item.get("title")), at: this.now, source: this.source });
  }

  back(page: string, entry: Y.Map<unknown>) {
    this.tree.transact(() => {
      reviewOf(this.tree).delete(`removed:${page}`);
      if (read(entry, "kept") === "1") write(entry, "kept", "0");
    });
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

function parseKeys(raw: string | undefined): string[] {
  if (!raw) return [];
  try {
    const value = JSON.parse(raw) as unknown;
    return Array.isArray(value) ? value.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

