import * as Y from "yjs";
import { blocksOf, childrenOf, newId, orderBetween, pagesOf } from "./model";

const IMPORTED = "imported";
export const REVIEW_KEY = "importReview";

export type ReviewChoice = "mine" | "notion" | "both" | "keep" | "trash";

export type ReviewItem =
  | { id: string; kind: "page"; page: string; title: string; at: number; source: string; version: string }
  | { id: string; kind: "column"; page: string; column: string; title: string; at: number; source: string; version: string }
  | { id: string; kind: "removed"; page: string; title: string; at: number; source: string; version: string };

export const reviewOf = (tree: Y.Doc) => tree.getMap<Y.Map<unknown>>(REVIEW_KEY);

function importedOf(entry: Y.Map<unknown>): Y.Map<unknown> {
  const found = entry.get(IMPORTED);
  if (found instanceof Y.Map) return found;
  const made = new Y.Map<unknown>();
  entry.set(IMPORTED, made);
  return made;
}

const write = (entry: Y.Map<unknown>, key: string, value: string) => {
  const map = importedOf(entry);
  if (map.get(key) !== value) map.set(key, value);
};

export function listReview(tree: Y.Doc): ReviewItem[] {
  const out: ReviewItem[] = [];
  reviewOf(tree).forEach((item, id) => {
    if (!(item instanceof Y.Map)) return;
    const kind = item.get("kind");
    const page = String(item.get("page") ?? "");
    const base = { id, page, title: String(item.get("title") ?? ""), at: Number(item.get("at") ?? 0), source: String(item.get("source") ?? ""), version: String(item.get("version") ?? "") };
    if (kind === "page") out.push({ ...base, kind });
    else if (kind === "removed") out.push({ ...base, kind });
    else if (kind === "column") out.push({ ...base, kind, column: String(item.get("column") ?? "") });
  });
  return out.sort((a, b) => a.at - b.at || (a.id < b.id ? -1 : 1));
}

export type ResolveHost = {
  tree: Y.Doc;
  by: string;
  now: number;
  doc(page: string): Promise<Y.Doc>;
  newDoc(page: string): Y.Doc;
  keepVersion?(page: string, doc: Y.Doc): Promise<void>;
};

function copyEntry(tree: Y.Doc, from: Y.Map<unknown>, patch: Record<string, unknown>, options: { props?: Record<string, unknown> } = {}): string {
  const id = newId();
  const fields: Record<string, unknown> = {};
  const values: Record<string, unknown> = {};
  for (const [k, v] of from.entries()) {
    if (k === IMPORTED) continue;
    if (k === "props") {
      if (v instanceof Y.Map) v.forEach((value, key) => (values[key] = value));
    } else if (!(v instanceof Y.AbstractType)) fields[k] = v;
  }
  Object.assign(fields, patch);
  const entry = new Y.Map<unknown>();
  const props = new Y.Map<unknown>();
  for (const [k, v] of Object.entries(fields)) entry.set(k, v);
  for (const [k, v] of Object.entries(options.props ?? values)) if (v !== null && v !== undefined) props.set(k, v);
  entry.set("props", props);
  pagesOf(tree).set(id, entry);
  return id;
}

function orderAfter(tree: Y.Doc, parent: string, sibling: string): string {
  const siblings = childrenOf(tree, parent);
  const at = siblings.findIndex((p) => p.id === sibling);
  return orderBetween(siblings[at]?.order ?? null, siblings[at + 1]?.order ?? null);
}

function setProps(entry: Y.Map<unknown>, values: Record<string, unknown>) {
  let props = entry.get("props");
  if (!(props instanceof Y.Map)) {
    props = new Y.Map<unknown>();
    entry.set("props", props);
  }
  for (const [k, v] of Object.entries(values)) {
    if (v === null || v === undefined) (props as Y.Map<unknown>).delete(k);
    else (props as Y.Map<unknown>).set(k, v);
  }
}

function keepBefore(host: ResolveHost, entry: Y.Map<unknown>, page: string, doc: Y.Doc): string {
  const { tree } = host;
  const keep = copyEntry(tree, entry, { title: `${String(entry.get("title") ?? "")} (before Notion's version)`, archivedAt: host.now, updatedAt: host.now, updatedBy: host.by, order: orderAfter(tree, String(entry.get("parent") ?? ""), page) });
  Y.applyUpdate(host.newDoc(keep), Y.encodeStateAsUpdate(doc));
  return keep;
}

export function makesCycle(tree: Y.Doc, page: string, parent: unknown): boolean {
  if (typeof parent !== "string" || !parent) return false;
  const pages = pagesOf(tree);
  const seen = new Set<string>();
  for (let at = parent; at && !seen.has(at); at = String(pages.get(at)?.get("parent") ?? "")) {
    if (at === page) return true;
    seen.add(at);
  }
  return false;
}

export async function resolveReview(host: ResolveHost, id: string, choice: ReviewChoice, version?: string): Promise<string | null> {
  const { tree } = host;
  const item = reviewOf(tree).get(id);
  if (!(item instanceof Y.Map)) return null;
  const itemVersion = String(item.get("version") ?? "");
  if (version !== undefined && itemVersion !== version) return null;
  const current = () => reviewOf(tree).get(id) === item && String(item.get("version") ?? "") === itemVersion && pagesOf(tree).get(page) === entry && entry?.get("deleted") !== true;
  const kind = item.get("kind");
  const page = String(item.get("page") ?? "");
  const entry = pagesOf(tree).get(page);
  const drop = () => tree.transact(() => reviewOf(tree).delete(id));
  if (!entry || entry.get("deleted") === true) {
    drop();
    return null;
  }
  if (kind === "removed") {
    if (choice === "trash") {
      tree.transact(() => {
        const parent = String(entry.get("parent") ?? "");
        let after = page;
        for (const child of childrenOf(tree, page, { archived: true })) {
          const childEntry = pagesOf(tree).get(child.id);
          if (!childEntry) continue;
          childEntry.set("parent", parent);
          childEntry.set("order", orderAfter(tree, parent, after));
          after = child.id;
        }
        entry.set("archivedAt", host.now);
        entry.set("updatedAt", host.now);
        entry.set("updatedBy", host.by);
        reviewOf(tree).delete(id);
      });
      return "trashed";
    }
    tree.transact(() => {
      write(entry, "kept", "1");
      reviewOf(tree).delete(id);
    });
    return "kept";
  }
  const markSeen = () => {
    if (kind === "column") write(entry, String(item.get("key") ?? `col:${String(item.get("column"))}`), String(item.get("fp") ?? ""));
    else write(entry, "fpmap", String(item.get("fpmap") ?? "{}"));
  };
  if (kind === "column") {
    const doc = await host.doc(page);
    const schema = doc.getMap<Y.Map<unknown>>("schema");
    const column = String(item.get("column") ?? "");
    const config = (item.get("config") ?? {}) as Record<string, unknown>;
    const build = (name: string) => {
      const col = new Y.Map<unknown>();
      for (const [k, v] of Object.entries(config)) {
        if (k === "options" && v && typeof v === "object") {
          const options = new Y.Map<unknown>();
          for (const [oid, o] of Object.entries(v as Record<string, Record<string, unknown>>)) {
            const om = new Y.Map<unknown>();
            for (const [ok, ov] of Object.entries(o ?? {})) om.set(ok, ov);
            options.set(oid, om);
          }
          col.set("options", options);
        } else col.set(k, k === "name" ? name : v);
      }
      return col;
    };
    if (!current()) return null;
    if (choice === "notion") {
      await host.keepVersion?.(page, doc);
      if (!current()) return null;
      keepBefore(host, entry, page, doc);
    }
    const existing = schema.get(column);
    if (choice === "notion" && item.get("patch") === true && existing instanceof Y.Map) doc.transact(() => {
      for (const [k, v] of Object.entries(config)) existing.set(k, v);
    });
    else if (choice === "notion") doc.transact(() => schema.set(column, build(String(config.name ?? column))));
    if (choice === "both") doc.transact(() => schema.set(newId(), build(`${String(config.name ?? column)} (Notion)`)));
    tree.transact(() => {
      markSeen();
      reviewOf(tree).delete(id);
    });
    return choice;
  }
  const fields = (item.get("fields") ?? {}) as Record<string, unknown>;
  const props = (item.get("props") ?? {}) as Record<string, unknown>;
  const body = item.get("body");
  if (choice === "notion") {
    const doc = await host.doc(page);
    if (!current()) return null;
    await host.keepVersion?.(page, doc);
    if (!current()) return null;
    tree.transact(() => {
      keepBefore(host, entry, page, doc);
      for (const [k, v] of Object.entries(fields)) if (k !== "parent" || !makesCycle(tree, page, v)) entry.set(k, v);
      setProps(entry, props);
      entry.set("updatedAt", host.now);
      entry.set("updatedBy", host.by);
      markSeen();
      reviewOf(tree).delete(id);
    });
    const fragment = blocksOf(doc);
    doc.transact(() => {
      if (fragment.length) fragment.delete(0, fragment.length);
    });
    if (body instanceof Uint8Array && body.length) Y.applyUpdate(doc, body);
    return "notion";
  }
  if (choice === "both") {
    const title = String(fields.title ?? entry.get("title") ?? "");
    const parentKind = pagesOf(tree).get(String(entry.get("parent") ?? ""))?.get("kind");
    const copy = copyEntry(tree, entry, { ...fields, title: `${title} (Notion)`, archivedAt: 0, createdAt: host.now, createdBy: host.by, updatedAt: host.now, updatedBy: host.by, order: orderAfter(tree, String(entry.get("parent") ?? ""), page) }, parentKind === "database" ? { props } : {});
    tree.transact(() => {
      const made = pagesOf(tree).get(copy);
      if (made) setProps(made, props);
      markSeen();
      reviewOf(tree).delete(id);
    });
    if (body instanceof Uint8Array && body.length) Y.applyUpdate(host.newDoc(copy), body);
    return "both";
  }
  tree.transact(() => {
    markSeen();
    reviewOf(tree).delete(id);
  });
  return "mine";
}
