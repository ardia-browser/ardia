import type * as Y from "yjs";
import { PageSlugs } from "../../shared/slugs";
import type { PageId } from "../../shared/protocol";

const slugs = new PageSlugs();
let source: Iterable<Y.Doc> | (() => Iterable<Y.Doc>) = [];

export function useSlugTrees(trees: Map<string, Y.Doc>) {
  source = () => trees.values();
}

export function pageSlugs(): PageSlugs {
  return slugs.refresh(typeof source === "function" ? source() : source);
}

export const pagePathOf = (page: PageId): string => pageSlugs().pathOf(page);
