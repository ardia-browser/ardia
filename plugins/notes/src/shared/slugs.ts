import type * as Y from "yjs";
import { isArchivedDeep, pageIdFromPath, pageList, type PageMeta } from "./model";
import type { PageId } from "./protocol";

export const RESERVED_ROUTES: readonly string[] = ["home", "search", "trash", "settings", "import", "new", "index.html"];

const PAGE_ID = /^[0-9a-f]{12}$/;
const MAX_SLUG = 60;
const FORMER_LIMIT = 500;

export function titleSlug(title: string): string {
  const cleaned = title
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/['’‘`]/g, "")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, MAX_SLUG)
    .replace(/-+$/g, "");
  return cleaned || "untitled";
}

export type SlugEntry = { id: PageId; title: string; createdAt: number; archived?: boolean };

const byClaim = (a: SlugEntry, b: SlugEntry) => Number(!!a.archived) - Number(!!b.archived) || a.createdAt - b.createdAt || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

export function assignSlugs(entries: readonly SlugEntry[]): Map<PageId, string> {
  const used = new Set<string>(RESERVED_ROUTES);
  const out = new Map<PageId, string>();
  const waiting: [SlugEntry, string][] = [];
  for (const entry of [...entries].sort(byClaim)) {
    if (out.has(entry.id)) continue;
    const base = titleSlug(entry.title);
    if (!used.has(base) && !PAGE_ID.test(base)) {
      used.add(base);
      out.set(entry.id, base);
    } else {
      out.set(entry.id, "");
      waiting.push([entry, base]);
    }
  }
  const next = new Map<string, number>();
  for (const [entry, base] of waiting) {
    let n = next.get(base) ?? 2;
    while (used.has(`${base}-${n}`)) n++;
    const slug = `${base}-${n}`;
    used.add(slug);
    next.set(base, n + 1);
    out.set(entry.id, slug);
  }
  return out;
}

export function slugEntries(trees: Iterable<Y.Doc>): SlugEntry[] {
  const found = new Map<PageId, { entry: SlugEntry; link: boolean }>();
  for (const tree of trees) {
    for (const meta of pageList(tree)) {
      if (meta.deleted) continue;
      const link = meta.sharedIn !== "";
      const seen = found.get(meta.id);
      if (seen && (link || !seen.link)) continue;
      found.set(meta.id, { entry: entryOf(tree, meta), link });
    }
  }
  return [...found.values()].map((f) => f.entry);
}

const entryOf = (tree: Y.Doc, meta: PageMeta): SlugEntry => ({ id: meta.id, title: meta.title, createdAt: meta.createdAt, archived: meta.archivedAt !== 0 || isArchivedDeep(tree, meta.id) });

export function routeSegment(path: string): string {
  const first = path.split(/[?#]/)[0]!.split("/").filter(Boolean)[0] ?? "";
  try {
    return decodeURIComponent(first).toLowerCase();
  } catch {
    return first.toLowerCase();
  }
}

export class PageSlugs {
  private lists: readonly unknown[] = [];
  private byId = new Map<PageId, string>();
  private bySlug = new Map<string, PageId>();
  private former = new Map<string, PageId>();

  refresh(trees: Iterable<Y.Doc>): this {
    const docs = [...trees];
    const lists = docs.map((tree) => pageList(tree));
    if (lists.length === this.lists.length && lists.every((list, i) => list === this.lists[i])) return this;
    this.lists = lists;
    this.load(slugEntries(docs));
    return this;
  }

  load(entries: readonly SlugEntry[]): this {
    const next = assignSlugs(entries);
    for (const [id, slug] of this.byId) {
      if (next.get(id) === slug) continue;
      this.former.delete(slug);
      this.former.set(slug, id);
    }
    while (this.former.size > FORMER_LIMIT) this.former.delete(this.former.keys().next().value!);
    this.byId = next;
    this.bySlug = new Map([...next].map(([id, slug]) => [slug, id]));
    return this;
  }

  slugOf(id: PageId): string | null {
    return this.byId.get(id) ?? null;
  }

  pathOf(id: PageId): string {
    return `/${this.byId.get(id) ?? id}`;
  }

  has(id: PageId): boolean {
    return this.byId.has(id);
  }

  resolve(path: string): PageId | null {
    const segment = routeSegment(path);
    if (!segment || RESERVED_ROUTES.includes(segment)) return null;
    const id = pageIdFromPath(segment);
    if (id && this.byId.has(id)) return id;
    const hit = this.bySlug.get(segment);
    if (hit) return hit;
    const former = this.former.get(segment);
    if (former && this.byId.has(former)) return former;
    return id;
  }
}
