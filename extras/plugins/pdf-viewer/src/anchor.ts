import type { Rect } from "./layout.ts";
import { unionRect } from "./marks.ts";
import { isPicture } from "./parse.ts";
import { plainLetter } from "./scripts.ts";
import type { Annot, FlowBlock } from "./types.ts";

export type TextPage = { chars: Array<{ text: string; rect: Rect }>; lines: Array<{ rect: Rect; start: number; end: number; rtl?: boolean }> };
export type Span = { start: number; end: number };
export type Leaf = { order: number; block: number; page: number; text: string };
export type ReadPart = { order: number; start: number; end: number; text: string };
export type ReadWash = { start: number; end: number; color: string; id: string };

const DROPPED = /[\s\u00ad\u002d\u2010\u2011\u2022*_^\ufe00-\ufe0f]/;
const LIGATURES: Record<string, string> = { "\ufb00": "ff", "\ufb01": "fi", "\ufb02": "fl", "\ufb03": "ffi", "\ufb04": "ffl", "\u2019": "'", "\u2018": "'", "\u201c": '"', "\u201d": '"' };

export type Squashed = { text: string; from: number[] };

export function squash(pieces: readonly string[] | string): Squashed {
  let text = "";
  const from: number[] = [];
  let at = 0;
  for (const piece of pieces) {
    for (const char of piece) {
      if (DROPPED.test(char)) continue;
      const plain = LIGATURES[char] ?? plainLetter(char);
      text += plain;
      for (let i = 0; i < plain.length; i++) from.push(at);
    }
    at += typeof pieces === "string" ? piece.length : 1;
  }
  return { text, from };
}

const LEAVES_A_PAGE = 8192;
export const MOST_ORDER = 1_000_000;
const ORDER_PAGES = Math.floor(MOST_ORDER / LEAVES_A_PAGE);
const ORDER_BEHIND = 32;

export function orderPage(from: number, run: { first: number; end: number }): number {
  return run.first >= from && run.end <= from + ORDER_PAGES ? from : Math.max(0, run.first - ORDER_BEHIND);
}

export function hostOrder(order: number, from: number): number {
  return order - from * LEAVES_A_PAGE;
}

export function ownOrder(order: number, from: number): number {
  return order + from * LEAVES_A_PAGE;
}

export function leavesOf(title: string, blocks: readonly FlowBlock[]): Leaf[] {
  const own = blocks.findIndex((block) => block.kind === "title" && block.page === 0);
  const leaves: Leaf[] = [{ order: 0, block: own, page: 0, text: own < 0 ? title : blocks[own].text }];
  let page = -1;
  let next = 0;
  blocks.forEach((block, index) => {
    if (block.page !== page) {
      page = block.page;
      next = page * LEAVES_A_PAGE + 1;
    }
    if (index === own || isPicture(block)) return;
    const lines = block.kind === "list" ? block.text.split("\n").map((line) => line.replace(/^[-•*]\s*/, "")) : [block.text];
    for (const text of lines) leaves.push({ order: next++, block: index, page: block.page, text });
  });
  return leaves;
}

export function spanRects(page: TextPage, span: Span): Rect[] {
  const rects: Rect[] = [];
  for (const line of page.lines) {
    const start = Math.max(line.start, span.start);
    const end = Math.min(line.end, span.end);
    const seen = page.chars.slice(start, Math.max(start, end)).filter((char) => char.text.trim() && char.rect.w > 0);
    const box = unionRect(seen.map((char) => char.rect));
    if (box) rects.push({ x: box.x, y: Math.min(box.y, line.rect.y), w: box.w, h: Math.max(box.h, line.rect.h) });
  }
  return rects;
}

const PROBE = 28;

function freeSpot(page: string, wanted: string, taken: readonly Span[]): number {
  let at = page.indexOf(wanted);
  while (at >= 0) {
    const over = taken.find((span) => span.start < at + wanted.length && at < span.end);
    if (!over) return at;
    at = page.indexOf(wanted, Math.max(at + 1, over.end - wanted.length + 1));
  }
  return -1;
}

export function leafStarts(page: Squashed, leaves: readonly Leaf[]): Map<number, number> {
  const starts = new Map<number, number>();
  const taken: Span[] = [];
  const wanted = leaves.map((leaf) => ({ order: leaf.order, text: squash(leaf.text).text })).filter(({ text }) => text);
  for (const { order, text } of wanted.sort((a, b) => b.text.length - a.text.length)) {
    const found = [text, text.slice(0, PROBE)].map((piece) => ({ piece, at: freeSpot(page.text, piece, taken) })).find(({ at }) => at >= 0);
    if (!found) continue;
    starts.set(order, found.at);
    taken.push({ start: found.at, end: found.at + found.piece.length });
  }
  return new Map([...starts].sort(([a], [b]) => a - b));
}

function firstAtOrAfter(from: readonly number[], index: number): number {
  const at = from.findIndex((entry) => entry >= index);
  return at < 0 ? from.length : at;
}

function spanOfPart(page: Squashed, leaves: ReadonlyMap<number, Leaf>, starts: ReadonlyMap<number, number>, part: ReadPart): Span | null {
  const leaf = leaves.get(part.order);
  const wanted = squash(part.text).text;
  if (!leaf || !wanted) return null;
  const inLeaf = squash(leaf.text);
  const start = starts.get(leaf.order);
  let at = -1;
  if (start !== undefined) {
    const exact = start + firstAtOrAfter(inLeaf.from, part.start);
    if (page.text.startsWith(wanted, exact)) at = exact;
  }
  if (at < 0) at = page.text.indexOf(wanted, start ?? 0);
  if (at < 0) return null;
  return { start: page.from[at], end: page.from[at + wanted.length - 1] + 1 };
}

export function rectsUnderRead(text: TextPage, leaves: readonly Leaf[], parts: readonly ReadPart[]): Rect[] {
  const page = squash(text.chars.map((char) => char.text));
  const starts = leafStarts(page, leaves);
  const byOrder = new Map(leaves.map((leaf) => [leaf.order, leaf]));
  return parts.flatMap((part) => {
    const span = spanOfPart(page, byOrder, starts, part);
    return span ? spanRects(text, span) : [];
  });
}

function covered(text: TextPage, rects: readonly Rect[]): Span | null {
  let start = -1;
  let end = -1;
  text.chars.forEach((char, index) => {
    const x = char.rect.x + char.rect.w / 2;
    const y = char.rect.y + char.rect.h / 2;
    if (!char.text.trim() || !rects.some((rect) => x >= rect.x && x <= rect.x + rect.w && y >= rect.y && y <= rect.y + rect.h)) return;
    if (start < 0) start = index;
    end = index + 1;
  });
  return start < 0 ? null : { start, end };
}

export function washesOn(text: TextPage, leaves: readonly Leaf[], annots: readonly Annot[]): Map<number, ReadWash[]> {
  const page = squash(text.chars.map((char) => char.text));
  const starts = leafStarts(page, leaves);
  const washes = new Map<number, ReadWash[]>();
  for (const annot of annots) {
    const span = covered(text, annot.rects);
    if (!span) continue;
    const first = firstAtOrAfter(page.from, span.start);
    const last = firstAtOrAfter(page.from, span.end);
    for (const leaf of leaves) {
      const at = starts.get(leaf.order);
      if (at === undefined) continue;
      const inLeaf = squash(leaf.text);
      const from = Math.max(first, at) - at;
      const to = Math.min(last, at + inLeaf.from.length) - at;
      if (from >= to) continue;
      const wash = { start: inLeaf.from[from], end: inLeaf.from[to - 1] + 1, color: annot.color, id: annot.id };
      washes.set(leaf.order, [...(washes.get(leaf.order) ?? []), wash]);
    }
  }
  return washes;
}

export function wordsUnder(text: TextPage, area: Rect): Rect[] {
  const middle = area.y + area.h / 2;
  const line = text.lines
    .filter((entry) => entry.rect.y < area.y + area.h && entry.rect.y + entry.rect.h > area.y)
    .sort((a, b) => Math.abs(a.rect.y + a.rect.h / 2 - middle) - Math.abs(b.rect.y + b.rect.h / 2 - middle))[0];
  if (!line) return [];
  let start = -1;
  let end = -1;
  for (let index = line.start; index < line.end; index++) {
    const char = text.chars[index];
    if (!char?.text.trim() || char.rect.x + char.rect.w <= area.x || char.rect.x >= area.x + area.w) continue;
    if (start < 0) start = index;
    end = index + 1;
  }
  if (start < 0) return [];
  while (start > line.start && text.chars[start - 1]?.text.trim()) start--;
  while (end < line.end && text.chars[end]?.text.trim()) end++;
  return spanRects(text, { start, end });
}

export function lineAt(text: TextPage, y: number): Rect | null {
  const near = text.lines.filter((line) => y >= line.rect.y - 4 && y <= line.rect.y + line.rect.h + 4);
  return near.sort((a, b) => Math.abs(a.rect.y + a.rect.h / 2 - y) - Math.abs(b.rect.y + b.rect.h / 2 - y))[0]?.rect ?? null;
}
