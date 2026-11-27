import * as Y from "yjs";
import { schemaOf, settingsOf, TITLE, viewMapOf, viewsOf } from "../../shared/database";
import { pagesOf } from "../../shared/model";
import type { Rebase } from "./rebase";

function cloneY(value: unknown): unknown {
  if (value instanceof Y.Map) {
    const out = new Y.Map<unknown>();
    value.forEach((v, k) => out.set(k, cloneY(v)));
    return out;
  }
  if (value instanceof Y.Array) {
    const out = new Y.Array<unknown>();
    out.push(value.toArray().map(cloneY));
    return out;
  }
  return value;
}

const plain = (value: unknown) => (value instanceof Y.AbstractType ? value.toJSON() : (value ?? null));

const nameOf = (entry: unknown) => (entry instanceof Y.Map ? String(entry.get("name") ?? "").trim().toLowerCase() : "");

function legacyView(doc: Y.Doc, id: string): Y.Map<unknown> | undefined {
  let found: Y.Map<unknown> | undefined;
  viewsOf(doc).forEach((entry) => {
    if (!found && entry instanceof Y.Map && entry.get("id") === id) found = entry;
  });
  return found;
}

function dropLegacyView(doc: Y.Doc, id: string) {
  const array = viewsOf(doc);
  for (let i = array.length - 1; i >= 0; i--) {
    const entry = array.get(i);
    if (entry instanceof Y.Map && entry.get("id") === id) array.delete(i, 1);
  }
}

function viewIds(doc: Y.Doc): Set<string> {
  const ids = new Set<string>(viewMapOf(doc).keys());
  viewsOf(doc).forEach((entry) => {
    if (entry instanceof Y.Map && typeof entry.get("id") === "string") ids.add(String(entry.get("id")));
  });
  return ids;
}

const OPTION_TYPES = new Set(["select", "multi_select", "status"]);
const TEXT_TYPES = new Set(["text", "url", "email", "phone"]);

export function compatibleTypes(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  const pair = new Set([String(a), String(b)]);
  return (pair.has("select") && pair.has("status")) || [...pair].every((t) => TEXT_TYPES.has(t));
}

function optionNames(col: unknown): Map<string, string> {
  const out = new Map<string, string>();
  const options = col instanceof Y.Map ? col.get("options") : undefined;
  if (options instanceof Y.Map) options.forEach((o, id) => {
    if (o instanceof Y.Map && o.get("deleted") !== true) out.set(String(o.get("name") ?? "").trim().toLowerCase(), id);
  });
  return out;
}

function rewriteStrings(value: unknown, from: string, to: string): unknown {
  if (typeof value === "string") return value.split(from).join(to);
  if (value instanceof Y.Map) {
    const out = new Y.Map<unknown>();
    value.forEach((v, k) => out.set(k.split(from).join(to), rewriteStrings(v, from, to)));
    return out;
  }
  if (value instanceof Y.Array) {
    const out = new Y.Array<unknown>();
    out.push(value.toArray().map((v) => rewriteStrings(v, from, to)));
    return out;
  }
  if (Array.isArray(value)) return value.map((v) => rewriteStrings(v, from, to));
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value as Record<string, unknown>).map(([k, v]) => [k.split(from).join(to), rewriteStrings(v, from, to)]));
  return value;
}

type SourceColumns = { props: Map<string, string>; names: Map<string, string>; options: Map<string, Map<string, string>> };

export function mapColumns(c: SourceColumns, target: Y.Doc, scratches: Y.Doc[], scratch: Y.Doc, entry: Y.Map<unknown>, rebase: Rebase) {
  const mine = schemaOf(target);
  const theirs = schemaOf(scratch);
  const live = (id: string) => {
    const col = mine.get(id);
    return col instanceof Y.Map && col.get("deleted") !== true ? col : null;
  };
  const used = new Set(rebase.markedKeys(entry, "colmap:rec:").values());
  const incoming = new Set(c.props.values());
  for (const [key, source] of c.props) {
    if (source === TITLE) continue;
    const scratchCol = theirs.get(source);
    if (!(scratchCol instanceof Y.Map)) continue;
    let local = rebase.marked(entry, `colmap:rec:${source}`);
    if (local && !live(local)) local = undefined;
    if (!local && live(source)) local = source;
    if (!local) {
      const name = String(c.names.get(key) ?? scratchCol.get("name") ?? "").trim().toLowerCase();
      const wanted = [...optionNames(scratchCol).keys()];
      const candidates: string[] = [];
      mine.forEach((col, id) => {
        if (id === TITLE || incoming.has(id) || used.has(id) || !live(id) || rebase.knows(entry, `col:${id}`)) return;
        if (nameOf(col) !== name || !compatibleTypes(col.get("type"), scratchCol.get("type"))) return;
        if (OPTION_TYPES.has(String(scratchCol.get("type"))) && wanted.some((n) => !optionNames(col).has(n))) return;
        candidates.push(id);
      });
      local = candidates.length === 1 ? candidates[0]! : source;
      if (local !== source) rebase.remember(entry, `col:${local}`, plain(mine.get(local)));
    }
    rebase.mark(entry, `colmap:rec:${source}`, local);
    used.add(local);
    if (local === source) continue;
    for (const doc of scratches) {
      const schema = schemaOf(doc);
      for (const id of [...schema.keys()]) {
        if (id !== source && !JSON.stringify(plain(schema.get(id))).includes(source)) continue;
        const moved = rewriteStrings(schema.get(id), source, local) as Y.Map<unknown>;
        const next = id === source && doc === scratch ? local : id;
        schema.delete(id);
        schema.set(next, moved);
      }
    }
    c.props.set(key, local);
    const localOptions = optionNames(mine.get(local));
    const sourceOptions = c.options.get(key);
    if (sourceOptions && localOptions.size) {
      const remapped = new Map<string, string>();
      const col = schemaOf(scratch).get(local);
      const options = col instanceof Y.Map ? col.get("options") : undefined;
      for (const [name, id] of sourceOptions) {
        const mineId = localOptions.get(name.trim().toLowerCase());
        remapped.set(name, mineId ?? id);
        if (mineId && options instanceof Y.Map && options.has(id) && !options.has(mineId)) {
          options.set(mineId, cloneY(options.get(id)));
          options.delete(id);
        }
      }
      c.options.set(key, remapped);
    }
  }
}

export function mergeDatabase(target: Y.Doc, scratch: Y.Doc, tree: Y.Doc, page: string, rebase: Rebase) {
  const entry = pagesOf(tree).get(page);
  if (!entry) return;
  const merge = (key: string, current: unknown, incoming: unknown, apply: () => void) => tree.transact(() => rebase.field(page, entry, key, plain(current), plain(incoming), () => target.transact(apply)));
  const mine = schemaOf(target);
  const theirs = schemaOf(scratch);
  theirs.forEach((col, id) => merge(`col:${id}`, mine.get(id), col, () => mine.set(id, cloneY(col) as Y.Map<unknown>)));
  for (const id of [...mine.keys()]) if (!theirs.has(id) && rebase.knows(entry, `col:${id}`)) merge(`col:${id}`, mine.get(id), null, () => mine.delete(id));
  const incomingViews = viewIds(scratch);
  const currentView = (doc: Y.Doc, id: string) => viewMapOf(doc).get(id) ?? legacyView(doc, id);
  for (const id of incomingViews)
    merge(`view:${id}`, currentView(target, id), currentView(scratch, id), () => {
      dropLegacyView(target, id);
      viewMapOf(target).set(id, cloneY(currentView(scratch, id)) as Y.Map<unknown>);
    });
  for (const id of viewIds(target))
    if (!incomingViews.has(id) && rebase.knows(entry, `view:${id}`))
      merge(`view:${id}`, currentView(target, id), null, () => {
        dropLegacyView(target, id);
        viewMapOf(target).delete(id);
      });
  const settings = settingsOf(target);
  const incomingSettings = settingsOf(scratch);
  incomingSettings.forEach((value, key) => merge(`set:${key}`, settings.get(key), value, () => settings.set(key, cloneY(value))));
  for (const key of [...settings.keys()]) if (!incomingSettings.has(key) && rebase.knows(entry, `set:${key}`)) merge(`set:${key}`, settings.get(key), null, () => settings.delete(key));
}
