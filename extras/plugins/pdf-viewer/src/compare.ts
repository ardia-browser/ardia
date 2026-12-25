export type CompareMode = "side-by-side" | "diff" | "text";
export type CompareFilterKind = "all" | "insert" | "delete" | "change";

export type CompareTextChange = {
  kind: string;
  subject?: string;
  textA?: string | null;
  textB?: string | null;
  label?: string | null;
};

export type ComparePageResult = {
  page: number;
  pageA?: number | null;
  pageB?: number | null;
  hasDiff: boolean;
  textChanges: CompareTextChange[];
  addedCount: number;
  removedCount: number;
  visualDiffRatio: number;
  imageA: string | null;
  imageB: string | null;
  imageDiff: string | null;
};

export type CompareResult = {
  otherName: string;
  pageCountA: number;
  pageCountB: number;
  changedPages: number[];
  summary?: {
    identical?: boolean;
    inserts?: number;
    deletes?: number;
    changes?: number;
    moves?: number;
    changedPageCount?: number;
    addedCount?: number;
    removedCount?: number;
  };
  pages: ComparePageResult[];
};

export type CompareViewState = {
  mode: CompareMode;
  pageIndex: number;
  filterKind: CompareFilterKind;
};

export function initialCompareViewState(result?: CompareResult | null): CompareViewState {
  const firstChanged = result && result.changedPages.length > 0 ? result.changedPages[0] : 0;
  return {
    mode: "side-by-side",
    pageIndex: firstChanged,
    filterKind: "all",
  };
}

export function summarizeCompareResult(result: CompareResult): {
  changedPagesCount: number;
  addedCount: number;
  removedCount: number;
  identical: boolean;
  badgeText: string;
} {
  const changedPagesCount = result.changedPages.length;
  const addedCount = result.pages.reduce((sum, p) => sum + (p.addedCount || 0), 0);
  const removedCount = result.pages.reduce((sum, p) => sum + (p.removedCount || 0), 0);
  const identical = result.summary?.identical !== false && changedPagesCount === 0 && addedCount === 0 && removedCount === 0 && result.pageCountA === result.pageCountB;
  if (identical) {
    return { changedPagesCount: 0, addedCount: 0, removedCount: 0, identical: true, badgeText: "Identical documents" };
  }
  const pageNoun = changedPagesCount === 1 ? "page" : "pages";
  const badgeText = changedPagesCount === 0 && !addedCount && !removedCount ? "Different, but not on any page" : `${changedPagesCount} ${pageNoun} changed · +${addedCount} / -${removedCount} text diffs`;
  return { changedPagesCount, addedCount, removedCount, identical: false, badgeText };
}

export function nextChangedPageIndex(changedPages: number[], currentPageIndex: number, delta: 1 | -1): number | null {
  if (!changedPages.length) return null;
  const sorted = [...new Set(changedPages)].sort((a, b) => a - b);
  if (delta === 1) {
    const after = sorted.find((page) => page > currentPageIndex);
    return after !== undefined ? after : sorted[0];
  }
  for (let i = sorted.length - 1; i >= 0; i--) {
    if (sorted[i] < currentPageIndex) return sorted[i];
  }
  return sorted[sorted.length - 1];
}

export function filterCompareChanges(changes: CompareTextChange[], filterKind: CompareFilterKind): CompareTextChange[] {
  if (filterKind === "all") return changes;
  return changes.filter((entry) => entry.kind === filterKind);
}

export function formatDiffRatio(ratio: number): string {
  if (!Number.isFinite(ratio) || ratio <= 0) return "0%";
  const pct = ratio * 100;
  if (pct < 0.1) return "<0.1%";
  return `${Math.round(pct * 10) / 10}%`;
}

export function comparePageLabel(page: ComparePageResult): string {
  const a = typeof page.pageA === "number" ? page.pageA + 1 : null;
  const b = typeof page.pageB === "number" ? page.pageB + 1 : null;
  if (a !== null && b !== null) return a === b ? `Page ${a}` : `A:${a} · B:${b}`;
  if (a !== null) return `Removed page A:${a}`;
  if (b !== null) return `Added page B:${b}`;
  return `Page ${page.page + 1}`;
}
