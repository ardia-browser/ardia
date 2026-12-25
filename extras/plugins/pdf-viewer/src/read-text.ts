import type { Leaf } from "./anchor.ts";
import { hasLetter, offsetsOf } from "./face.ts";
import type { Weight } from "./face.ts";
import { partitionPoint } from "./layout.ts";
import type { Rect } from "./layout.ts";
import { isPicture } from "./parse.ts";
import { PAGE_RULE, READ_GAP, READ_TOP, blockLook, pictureSize } from "./read.ts";
import type { FlowBlock } from "./types.ts";

export const AUTHOR_LINE = 18;
export const BULLET = 10;
export const LIST_GAP = 6;
export const TITLE_SCALE = 1.9;
const BULLET_ROOM = BULLET + 12;
const QUOTE_ROOM = 18;
export const CODE_PAD = { x: 16, y: 12 };
export const REACH_SIDE = 12;

export type Reach = { top: number; bottom: number };

export function readReach(block: FlowBlock | null, at: number, count: number): Reach {
  const half = READ_GAP / 2;
  if (!block) return { top: READ_TOP, bottom: 0 };
  const top = half + blockLook(block, 1).before + (block.kind === "code" ? CODE_PAD.y : 0);
  return { top: at ? LIST_GAP / 2 : top, bottom: at < count - 1 ? LIST_GAP / 2 : half + (block.kind === "code" ? CODE_PAD.y : 0) };
}
const TITLE_GAP = 8;

export type TextRun = { text: string; x: number };
export type TextLine = { start: number; end: number; runs: TextRun[] };
export type TextBox = { leaf: Leaf; x: number; y: number; w: number; size: number; line: number; weight: Weight; lines: TextLine[]; offsets: Float64Array };
export type PageText = { height: number; boxes: TextBox[]; blocks: Array<{ y: number; h: number }> };
export type PageInput = { page: number; title: Leaf | null; author: boolean; blocks: readonly FlowBlock[]; leavesOf: (block: FlowBlock) => readonly Leaf[]; size: number; body: number; column: number };
export type Hit = { order: number; at: number; over: number };
export type Range = { order: number; start: number; end: number };
export type Grain = "char" | "word" | "block";
export type ReadPick = { from: Range; to: Range; grain: Grain };
export type Span = { first: { order: number; at: number }; last: { order: number; at: number } };

const shown = (text: string): string => text.replaceAll("\t", "\u00a0\u00a0\u00a0\u00a0");

function runsOf(text: string, start: number, end: number, offsets: Float64Array): TextRun[] {
  const runs: TextRun[] = [];
  let from = start;
  let known: boolean | null = null;
  const close = (to: number) => {
    if (to > from) runs.push({ text: shown(text.slice(from, to)), x: offsets[from] - offsets[start] });
    from = to;
  };
  for (let at = start; at < end; ) {
    const char = String.fromCodePoint(text.codePointAt(at) ?? 32);
    const next = hasLetter(char);
    if (known !== null && next !== known) close(at);
    known = next;
    at += char.length;
  }
  close(end);
  return runs;
}

export function wrapLines(text: string, offsets: Float64Array, width: number): TextLine[] {
  const lines: TextLine[] = [];
  const add = (start: number, end: number) => {
    let stop = end;
    while (stop > start && text[stop - 1] === " ") stop--;
    lines.push({ start, end: stop, runs: runsOf(text, start, stop, offsets) });
  };
  let start = 0;
  let turn = 0;
  for (let at = 0; at < text.length; at++) {
    const char = text[at];
    if (char === "\n") {
      add(start, at);
      start = turn = at + 1;
      continue;
    }
    if (char === " ") {
      turn = at + 1;
      continue;
    }
    while (offsets[at + 1] - offsets[start] > width && at > start) {
      const low = text.charCodeAt(at) >= 0xdc00 && text.charCodeAt(at) <= 0xdfff;
      const cut = turn > start ? turn : low ? at - 1 : at;
      if (cut <= start) break;
      add(start, cut);
      start = cut;
    }
    if (char === "-" || char === "\u2013" || char === "\u2014" || char === "/") turn = at + 1;
  }
  add(start, text.length);
  return lines;
}

export function layoutPage(input: PageInput): PageText {
  const { page, title, author, blocks, size, body, column } = input;
  const boxes: TextBox[] = [];
  const placed: PageText["blocks"] = [];
  const add = (leaf: Leaf, x: number, y: number, w: number, points: number, lineHeight: number, weight: Weight): number => {
    const at = Math.round(points * 100) / 100;
    const offsets = offsetsOf(leaf.text, at, weight);
    const line = Math.round(at * lineHeight);
    const lines = wrapLines(leaf.text, offsets, w);
    boxes.push({ leaf, x, y, w, size: at, line, weight, lines, offsets });
    return lines.length * line;
  };
  let y = PAGE_RULE;
  if (page === 0) {
    y = READ_TOP;
    if (title) y += add(title, 0, y, column, size * TITLE_SCALE, 1.25, "bold");
    y += (author ? TITLE_GAP + AUTHOR_LINE : 0) + READ_GAP;
  }
  for (const block of blocks) {
    y += READ_GAP;
    const top = y;
    if (isPicture(block)) {
      y += pictureSize(block, size, body, column).h;
      placed.push({ y: top, h: y - top });
      continue;
    }
    const look = blockLook(block, size);
    const code = block.kind === "code";
    const left = code ? CODE_PAD.x : block.kind === "quote" ? QUOTE_ROOM : block.kind === "list" ? BULLET_ROOM : 0;
    const right = code ? CODE_PAD.x : 0;
    y += look.before + (code ? CODE_PAD.y : 0);
    input.leavesOf(block).forEach((leaf, index) => {
      if (block.kind === "list" && index > 0) y += LIST_GAP;
      y += add(leaf, left, y, column - left - right, look.size, look.line, block.kind === "heading" ? "semibold" : "regular");
    });
    if (code) y += CODE_PAD.y;
    placed.push({ y: top, h: y - top });
  }
  return { height: y + READ_GAP, boxes, blocks: placed };
}

const isLowSurrogate = (text: string, at: number): boolean => (text.charCodeAt(at) & 0xfc00) === 0xdc00;

const boxHeight = (box: TextBox): number => box.lines.length * box.line;

export function hitText(boxes: readonly TextBox[], x: number, y: number): Hit | null {
  if (!boxes.length) return null;
  const below = partitionPoint(boxes.length, (index) => boxes[index].y + boxHeight(boxes[index]) <= y);
  let box = boxes[Math.min(below, boxes.length - 1)];
  const before = boxes[below - 1];
  if (before && (below === boxes.length || y - (before.y + boxHeight(before)) < box.y - y)) box = before;
  const line = box.lines[Math.max(0, Math.min(box.lines.length - 1, Math.floor((y - box.y) / box.line)))];
  const { offsets } = box;
  const goal = offsets[line.start] + x - box.x;
  const past = line.start + partitionPoint(line.end - line.start, (index) => offsets[line.start + index + 1] <= goal);
  const near = Math.max(line.start, Math.min(past, line.end - 1));
  const over = near > line.start && isLowSurrogate(box.leaf.text, near) ? near - 1 : near;
  const next = Math.min(line.end, over + Math.max(1, String.fromCodePoint(box.leaf.text.codePointAt(over) ?? 32).length));
  const at = past >= line.end ? line.end : goal - offsets[over] > (offsets[next] - offsets[over]) / 2 ? next : over;
  return { order: box.leaf.order, at, over };
}

const WORD = /[\p{L}\p{N}\p{M}_'\u2019]/u;

export function rangeAt(hit: Hit, text: string, grain: Grain): Range {
  const { order } = hit;
  if (grain === "char") return { order, start: hit.at, end: hit.at };
  if (grain === "block") return { order, start: 0, end: text.length };
  const chars = [...text.slice(0, hit.over)];
  const rest = [...text.slice(hit.over)];
  const kind = (char: string | undefined) => (char === undefined ? "" : WORD.test(char) ? "word" : /\s/.test(char) ? "space" : "mark");
  const wanted = kind(rest[0]);
  let start = hit.over;
  let end = hit.over;
  if (wanted === "mark") end += rest[0].length;
  else {
    while (chars.length && kind(chars.at(-1)) === wanted) start -= chars.pop()?.length ?? 1;
    for (const char of rest) {
      if (kind(char) !== wanted) break;
      end += char.length;
    }
  }
  return { order, start, end };
}

export function spanOf(pick: ReadPick): Span | null {
  const { from, to } = pick;
  const ahead = from.order < to.order || (from.order === to.order && from.start <= to.start);
  const [low, high] = ahead ? [from, to] : [to, from];
  const first = { order: low.order, at: low.start };
  const last = { order: high.order, at: low.order === high.order ? Math.max(low.end, high.end) : high.end };
  return first.order === last.order && first.at === last.at ? null : { first, last };
}

export function partOf(span: Span, leaf: Leaf): { start: number; end: number } | null {
  if (leaf.order < span.first.order || leaf.order > span.last.order) return null;
  const start = leaf.order === span.first.order ? span.first.at : 0;
  const end = leaf.order === span.last.order ? span.last.at : leaf.text.length;
  return end > start ? { start, end } : null;
}

export function markRects(box: TextBox, start: number, end: number): Rect[] {
  const rects: Rect[] = [];
  box.lines.forEach((line, index) => {
    const from = Math.max(start, line.start);
    const to = Math.min(end, line.end);
    if (to > from) rects.push({ x: box.x + box.offsets[from] - box.offsets[line.start], y: box.y + index * box.line, w: box.offsets[to] - box.offsets[from], h: box.line });
  });
  return rects;
}
