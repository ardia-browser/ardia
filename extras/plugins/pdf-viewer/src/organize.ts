import { stackOf, stackWindow } from "./thumbs.ts";
import type { Stack, Window } from "./thumbs.ts";

export type OrganizeTab = "organize" | "merge" | "split" | "extract";
export type OutlineMode = "keep" | "files" | "none";
export type SplitModeKind = "ranges" | "every" | "all";

export type OrganizeItem = {
  page: number | null;
  rotate?: number;
};

export type OrganizeCard = {
  id: string;
  page: number | null;
  rotate: number;
};

export type OrganizeMergeRequest = {
  paths: string[];
  destPath: string;
  outlineMode: OutlineMode;
};

export type OrganizeSplitRequest = {
  destDir: string;
  mode: SplitModeKind;
  ranges?: string;
  every?: number;
  prefix?: string;
};

export type OrganizeExtractRequest = {
  pages: number[];
  destPath: string;
};

export type SplitPreviewItem = {
  index: number;
  filename: string;
  pages: number[];
};

function parseSinglePage(raw: string, total: number): number {
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) {
    throw new Error(`Invalid page number "${trimmed || raw}"`);
  }
  const value = Number.parseInt(trimmed, 10);
  if (!Number.isSafeInteger(value) || value < 1 || value > total) {
    throw new Error(`Page ${value} is out of range (1-${total})`);
  }
  return value - 1;
}

export function parseRangesText(input: string, total: number): number[][] {
  if (!Number.isInteger(total) || total <= 0) {
    throw new Error("Document has no pages");
  }
  const trimmed = input.trim();
  if (!trimmed) {
    throw new Error("Enter at least one page or range");
  }
  const groups: number[][] = [];
  for (const segment of trimmed.split(",")) {
    const part = segment.trim();
    if (!part) {
      throw new Error("Empty page range segment");
    }
    const dash = part.indexOf("-");
    if (dash >= 0) {
      const left = part.slice(0, dash);
      const right = part.slice(dash + 1);
      if (right.includes("-")) {
        throw new Error(`Invalid page range "${part}"`);
      }
      const start = parseSinglePage(left, total);
      const end = parseSinglePage(right, total);
      if (start > end) {
        throw new Error(`Reversed page range "${part}"`);
      }
      const group: number[] = [];
      for (let page = start; page <= end; page++) {
        group.push(page);
      }
      groups.push(group);
    } else {
      groups.push([parseSinglePage(part, total)]);
    }
  }
  return groups;
}

export function parseExtractPages(input: string, total: number): number[] {
  return parseRangesText(input, total).flat();
}

export function formatPagesAsRanges(pages: ReadonlyArray<number>): string {
  const sorted = [...new Set(pages.filter((p) => Number.isInteger(p) && p >= 0))].sort((a, b) => a - b);
  if (!sorted.length) return "";
  const parts: string[] = [];
  let start = sorted[0];
  let end = sorted[0];
  for (let i = 1; i < sorted.length; i++) {
    if (sorted[i] === end + 1) {
      end = sorted[i];
    } else {
      parts.push(start === end ? `${start + 1}` : `${start + 1}-${end + 1}`);
      start = sorted[i];
      end = sorted[i];
    }
  }
  parts.push(start === end ? `${start + 1}` : `${start + 1}-${end + 1}`);
  return parts.join(", ");
}

export function createInitialCards(pageCount: number): OrganizeCard[] {
  const count = Math.max(0, Math.floor(pageCount));
  const cards: OrganizeCard[] = [];
  for (let page = 0; page < count; page++) {
    cards.push({ id: `p-${page}`, page, rotate: 0 });
  }
  return cards;
}

export function normalizeRotation(degrees: number | undefined): number {
  const raw = degrees ?? 0;
  if (!Number.isFinite(raw) || raw % 90 !== 0) {
    throw new Error(`Rotation must be a multiple of 90 degrees, got ${raw}`);
  }
  return ((raw % 360) + 360) % 360;
}

export function buildOrganizeItems(cards: ReadonlyArray<{ page: number | null; rotate?: number }>, pageCount?: number): OrganizeItem[] {
  if (!cards.length) {
    throw new Error("Document must keep at least one page");
  }
  return cards.map((card) => {
    if (card.page !== null) {
      if (!Number.isInteger(card.page) || card.page < 0) {
        throw new Error(`Invalid page index ${String(card.page)}`);
      }
      if (pageCount !== undefined && card.page >= pageCount) {
        throw new Error(`Page ${card.page + 1} is out of range (1-${pageCount})`);
      }
    }
    const rotate = normalizeRotation(card.rotate);
    return rotate === 0 ? { page: card.page } : { page: card.page, rotate };
  });
}

export function moveSelectedCards(cards: ReadonlyArray<OrganizeCard>, selected: ReadonlySet<string>, direction: -1 | 1): OrganizeCard[] {
  if (!selected.size || cards.length < 2) return cards.slice();
  const next = cards.slice();
  if (direction === -1) {
    for (let i = 1; i < next.length; i++) {
      if (selected.has(next[i].id) && !selected.has(next[i - 1].id)) {
        const tmp = next[i - 1];
        next[i - 1] = next[i];
        next[i] = tmp;
      }
    }
  } else {
    for (let i = next.length - 2; i >= 0; i--) {
      if (selected.has(next[i].id) && !selected.has(next[i + 1].id)) {
        const tmp = next[i + 1];
        next[i + 1] = next[i];
        next[i] = tmp;
      }
    }
  }
  return next;
}

export function duplicateSelectedCards(cards: ReadonlyArray<OrganizeCard>, selected: ReadonlySet<string>, nextId: () => string): OrganizeCard[] {
  if (!selected.size) return cards.slice();
  const next: OrganizeCard[] = [];
  for (const card of cards) {
    next.push(card);
    if (selected.has(card.id)) {
      next.push({ id: nextId(), page: card.page, rotate: card.rotate });
    }
  }
  return next;
}

export function rotateSelectedCards(cards: ReadonlyArray<OrganizeCard>, selected: ReadonlySet<string>, delta: number): OrganizeCard[] {
  const step = normalizeRotation(delta);
  if (!selected.size || step === 0) return cards.slice();
  return cards.map((card) => (selected.has(card.id) ? { ...card, rotate: (card.rotate + step) % 360 } : card));
}

export function insertBlankCard(cards: ReadonlyArray<OrganizeCard>, selected: ReadonlySet<string>, id: string): OrganizeCard[] {
  const next = cards.slice();
  let insertAt = next.length;
  for (let i = next.length - 1; i >= 0; i--) {
    if (selected.has(next[i].id)) {
      insertAt = i + 1;
      break;
    }
  }
  next.splice(insertAt, 0, { id, page: null, rotate: 0 });
  return next;
}

export function removeSelectedCards(cards: ReadonlyArray<OrganizeCard>, selected: ReadonlySet<string>): OrganizeCard[] {
  if (!selected.size) return cards.slice();
  const kept = cards.filter((card) => !selected.has(card.id));
  return kept.length ? kept : cards.slice();
}

export function sanitizeSplitPrefix(raw: string | undefined, fallback = "split"): string {
  const base = (raw ?? "").trim().replace(/\.pdf$/i, "");
  const cleaned = base
    .replace(/[/\\:\0]/g, "-")
    .replace(/^[\s.]+|[\s.]+$/g, "");
  return cleaned || fallback;
}

export function previewSplitParts(
  mode: SplitModeKind,
  total: number,
  options: { ranges?: string; every?: number; prefix?: string } = {},
): { parts: SplitPreviewItem[]; error: string | null } {
  if (!Number.isInteger(total) || total <= 0) {
    return { parts: [], error: "Document has no pages" };
  }
  const prefix = sanitizeSplitPrefix(options.prefix, "split");
  try {
    let groups: number[][];
    if (mode === "ranges") {
      groups = parseRangesText(options.ranges ?? "", total);
    } else if (mode === "every") {
      const n = options.every ?? 0;
      if (!Number.isInteger(n) || n < 1) {
        return { parts: [], error: "Enter a whole number of at least 1 page per file" };
      }
      groups = [];
      for (let i = 0; i < total; i += n) {
        const chunk: number[] = [];
        for (let p = i; p < Math.min(total, i + n); p++) chunk.push(p);
        groups.push(chunk);
      }
    } else {
      groups = Array.from({ length: total }, (_, i) => [i]);
    }
    const parts = groups.map((pages, i) => ({
      index: i + 1,
      filename: `${prefix}-part-${i + 1}.pdf`,
      pages,
    }));
    return { parts, error: null };
  } catch (err: unknown) {
    return { parts: [], error: err instanceof Error ? err.message : String(err) };
  }
}

export type GridPress = { index: number; x: number; y: number; at: { x: number; y: number }; moving: boolean; slot: number; edge: -1 | 0 | 1 };
export type ClickKeys = { shift: boolean; toggle: boolean };

export function pickRange(ids: readonly string[], from: string | null, to: string): string[] {
  const end = ids.indexOf(to);
  const start = from === null ? end : ids.indexOf(from);
  if (end < 0) return [];
  return ids.slice(Math.min(start < 0 ? end : start, end), Math.max(start, end) + 1);
}

export function clickSelection(ids: readonly string[], selected: readonly string[], anchor: string | null, id: string, keys: ClickKeys): { selected: string[]; anchor: string | null } {
  if (keys.shift) {
    const from = anchor !== null && ids.includes(anchor) ? anchor : id;
    const range = pickRange(ids, from, id);
    return { selected: keys.toggle ? [...new Set([...selected, ...range])] : range, anchor: from };
  }
  if (keys.toggle) return { selected: selected.includes(id) ? selected.filter((entry) => entry !== id) : [...selected, id], anchor: id };
  return selected.length === 1 && selected[0] === id ? { selected: [], anchor: null } : { selected: [id], anchor: id };
}

export function cellAt(point: { x: number; y: number }, across: number, cell: { w: number; h: number }, count: number): number {
  const column = Math.floor(point.x / cell.w);
  const index = Math.floor(point.y / cell.h) * across + column;
  return column < 0 || column >= across || point.y < 0 || index >= count ? -1 : index;
}

export function slotAt(point: { x: number; y: number }, across: number, cell: { w: number; h: number }, count: number): number {
  const rows = Math.max(1, Math.ceil(count / across));
  const row = Math.max(0, Math.min(rows - 1, Math.floor(point.y / cell.h)));
  const column = Math.max(0, Math.min(across, Math.round(point.x / cell.w)));
  return Math.min(count, row * across + column);
}

export function dropCards(cards: ReadonlyArray<OrganizeCard>, selected: ReadonlySet<string>, slot: number): OrganizeCard[] {
  const moving = cards.filter((card) => selected.has(card.id));
  const before = cards.slice(0, slot).filter((card) => !selected.has(card.id));
  const after = cards.slice(slot).filter((card) => !selected.has(card.id));
  return [...before, ...moving, ...after];
}

export function cutParts(parts: ReadonlyArray<{ pages: number[] }>, part: number, after: number): number[][] {
  return parts.flatMap(({ pages }, index) => {
    const at = index === part ? pages.indexOf(after) + 1 : 0;
    return at > 0 && at < pages.length ? [pages.slice(0, at), pages.slice(at)] : [pages];
  });
}

export function joinsNext(parts: ReadonlyArray<{ pages: number[] }>, part: number): boolean {
  const end = parts[part]?.pages.at(-1);
  return end !== undefined && parts[part + 1]?.pages[0] === end + 1;
}

export function joinParts(parts: ReadonlyArray<{ pages: number[] }>, part: number): number[][] {
  if (!joinsNext(parts, part)) return parts.map(({ pages }) => pages);
  return parts.flatMap(({ pages }, index) => (index === part + 1 ? [] : index === part ? [[...pages, ...parts[part + 1].pages]] : [pages]));
}

export function rangesOf(groups: ReadonlyArray<ReadonlyArray<number>>): string {
  return groups.map((pages) => (pages.length === 1 ? `${pages[0] + 1}` : `${pages[0] + 1}-${pages[pages.length - 1] + 1}`)).join(", ");
}

export type SplitRow = { kind: "head"; part: number; height: number } | { kind: "pages"; part: number; from: number; to: number; last: boolean; height: number } | { kind: "cut"; part: number; joins: boolean; height: number };

export const SPLIT_HEAD = 32;
export const SPLIT_CUT = 26;

export const splitRows = remembered((parts: ReadonlyArray<{ pages: number[] }>, across: number, rowHeight: number): SplitRow[] => {
  const rows: SplitRow[] = [];
  parts.forEach(({ pages }, part) => {
    rows.push({ kind: "head", part, height: SPLIT_HEAD });
    for (let from = 0; from < pages.length; from += across) rows.push({ kind: "pages", part, from, to: Math.min(pages.length, from + across), last: from + across >= pages.length, height: rowHeight });
    if (part < parts.length - 1) rows.push({ kind: "cut", part, joins: joinsNext(parts, part), height: SPLIT_CUT });
  });
  return rows;
});

const rowStack = remembered((rows: ReadonlyArray<{ height: number }>): Stack => stackOf(rows.length, (index) => rows[index].height));

export function rowWindow(rows: ReadonlyArray<{ height: number }>, scrollTop: number, viewHeight: number): Window {
  return stackWindow(rowStack(rows), scrollTop, viewHeight);
}

export type OrganizeState = {
  tab: OrganizeTab;
  cards: OrganizeCard[];
  selected: string[];
  nextId: number;
  mergePaths: string[];
  outlineMode: OutlineMode;
  splitMode: SplitModeKind;
  splitRanges: string;
  splitEvery: string;
  splitPrefix: string;
  extractInput: string;
  gridTop: number;
  gridHeight: number;
  gridScroll: { top: number; nonce: number };
  anchor: string | null;
  press: GridPress | null;
  cutHover: string | null;
};

export function initialOrganizeState(options: { tab?: OrganizeTab; pageCount: number; docPath?: string | null; docName?: string }): OrganizeState {
  const { pageCount } = options;
  const half = Math.max(1, Math.ceil(pageCount / 2));
  return {
    tab: options.tab ?? "organize",
    cards: createInitialCards(pageCount),
    selected: [],
    nextId: 1,
    mergePaths: options.docPath ? [options.docPath] : [],
    outlineMode: "keep",
    splitMode: "ranges",
    splitRanges: pageCount > 1 ? `1-${half}, ${half + 1}-${pageCount}` : pageCount === 1 ? "1" : "",
    splitEvery: "1",
    splitPrefix: sanitizeSplitPrefix(options.docName, "split"),
    extractInput: "",
    gridTop: 0,
    gridHeight: 360,
    gridScroll: { top: 0, nonce: 0 },
    anchor: null,
    press: null,
    cutHover: null,
  };
}

export const cardsChanged = remembered((cards: ReadonlyArray<OrganizeCard>, pageCount: number): boolean => cards.length !== pageCount || cards.some((card, index) => card.page !== index || card.rotate !== 0));

export function movePath(paths: readonly string[], index: number, delta: -1 | 1): string[] {
  const target = index + delta;
  const next = [...paths];
  if (index < 0 || index >= next.length || target < 0 || target >= next.length) return next;
  [next[index], next[target]] = [next[target], next[index]];
  return next;
}

export function splitEveryValue(raw: string): number {
  const trimmed = raw.trim();
  return /^\d+$/.test(trimmed) ? Number.parseInt(trimmed, 10) : 0;
}

function remembered<A extends unknown[], R>(make: (...args: A) => R): (...args: A) => R {
  let last: { args: A; made: R } | null = null;
  return (...args) => {
    if (last && last.args.every((arg, index) => Object.is(arg, args[index]))) return last.made;
    last = { args, made: make(...args) };
    return last.made;
  };
}

const splitParts = remembered((mode: SplitModeKind, count: number, ranges: string, every: string, prefix: string) => previewSplitParts(mode, count, { ranges, every: splitEveryValue(every), prefix }));

export function splitPreviewOf(state: OrganizeState, pageCount: number): { parts: SplitPreviewItem[]; error: string | null } {
  return splitParts(state.splitMode, pageCount, state.splitRanges, state.splitEvery, state.splitPrefix);
}

export const extractSelection = remembered((input: string, pageCount: number): { pages: number[]; error: string | null } => {
  if (!input.trim()) return { pages: [], error: "Select the pages to extract" };
  try {
    return { pages: parseExtractPages(input, pageCount), error: null };
  } catch (error: unknown) {
    return { pages: [], error: error instanceof Error ? error.message : String(error) };
  }
});

export const setOf = remembered((values: ReadonlyArray<string | number>): ReadonlySet<string | number> => new Set(values));

export function toggleExtractPage(input: string, page: number, pageCount: number): string {
  const chosen = new Set(extractSelection(input, pageCount).pages);
  if (chosen.has(page)) chosen.delete(page);
  else chosen.add(page);
  return formatPagesAsRanges([...chosen]);
}

export function organizeBlocker(state: OrganizeState, pageCount: number): string | null {
  if (state.tab === "organize") return cardsChanged(state.cards, pageCount) ? null : "No changes yet";
  if (state.tab === "merge") return state.mergePaths.length < 2 ? "Add at least two PDFs" : null;
  if (state.tab === "split") return splitPreviewOf(state, pageCount).error;
  return extractSelection(state.extractInput, pageCount).error;
}
