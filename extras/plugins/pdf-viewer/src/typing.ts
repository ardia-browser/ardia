import { advanceOf, glyphOf } from "./glyphs.ts";
import type { Point, Rect, Size } from "./layout.ts";

export type Typed = { text: string; caret: number; anchor: number };
export type TextLook = { size: number; color: string; opacity: number };
export type TypedLine = { start: number; end: number; words: Array<{ text: string; x: number }>; width: number };
export type Stroke = { key: string; keyChar?: string | null; modifiers: { shift: boolean; control: boolean; alt: boolean; platform: boolean } };

export const TEXT_PAD = 2;
export const LINE = 1.2;
export const RISE = 0.94;
export const LEAST_SIZE = 4;
export const MOST_SIZE = 200;
const LEAST_ROOM = 48;
const LEAST_WIDTH = 12;
const SLACK = 0.5;
const SNUG = 1.5;

export function widthOf(text: string, size: number): number {
  let sum = 0;
  for (const char of text) sum += advanceOf(char);
  return (sum * size) / 1000;
}

export function linesOf(text: string, size: number, room: number): TypedLine[] {
  const lines: TypedLine[] = [];
  const fits = (start: number, end: number) => widthOf(text.slice(start, end).replace(/ +$/, ""), size) <= room;
  const add = (start: number, end: number) => {
    const words: TypedLine["words"] = [];
    for (const match of text.slice(start, end).matchAll(/[^ ]+/g)) words.push({ text: match[0], x: widthOf(text.slice(start, start + match.index), size) });
    lines.push({ start, end, words, width: widthOf(text.slice(start, end), size) });
  };
  let from = 0;
  for (const part of text.split("\n")) {
    let start = from;
    let end = from;
    let at = from;
    for (const word of part.split(" ")) {
      const stop = at + word.length;
      if (!fits(start, stop)) {
        if (at > from) {
          add(start, end);
          start = at;
        }
        for (let next = at; next < stop; ) {
          const step = String.fromCodePoint(text.codePointAt(next) ?? 32).length;
          if (next > start && !fits(start, next + step)) {
            add(start, next);
            start = next;
          }
          next += step;
        }
      }
      end = stop;
      at = stop + 1;
    }
    add(start, end);
    from += part.length + 1;
  }
  return lines;
}

export function lineOfCaret(lines: readonly TypedLine[], caret: number): number {
  let row = 0;
  lines.forEach((line, index) => {
    if (caret >= line.start) row = index;
  });
  return row;
}

export function caretSpot(text: string, lines: readonly TypedLine[], caret: number, size: number): Point {
  const row = lineOfCaret(lines, caret);
  const line = lines[row];
  return { x: widthOf(text.slice(line.start, Math.min(line.end, caret)), size), y: row * size * LINE };
}

export function caretNear(text: string, lines: readonly TypedLine[], size: number, point: Point): number {
  const line = lines[Math.max(0, Math.min(lines.length - 1, Math.floor(point.y / (size * LINE))))];
  let at = line.start;
  let x = 0;
  while (at < line.end) {
    const char = String.fromCodePoint(text.codePointAt(at) ?? 32);
    const wide = widthOf(char, size);
    if (point.x < x + wide / 2) break;
    x += wide;
    at += char.length;
  }
  return at;
}

export function roomAt(at: Point, page: Size): number {
  return Math.max(LEAST_ROOM, page.w - at.x - 2 * TEXT_PAD - 4);
}

export type TextBox = { rect: Rect; lines: TypedLine[] };

export function boxOfText(text: string, size: number, at: Point, room: number | null, page: Size): TextBox {
  const lines = linesOf(text, size, room ?? roomAt(at, page));
  const w = (room ?? Math.max(LEAST_WIDTH, ...lines.map((line) => line.width)) + SLACK) + 2 * TEXT_PAD;
  const h = lines.length * size * LINE + 2 * TEXT_PAD;
  return { lines, rect: { x: at.x, y: Math.max(0, Math.min(at.y, page.h - h)), w, h } };
}

export function keptRoom(rect: Rect, text: string, size: number, page: Size): number | null {
  const own = boxOfText(text, size, rect, null, page).rect;
  return Math.abs(own.w - rect.w) <= SNUG && Math.abs(own.h - rect.h) <= SNUG ? null : rect.w - 2 * TEXT_PAD;
}

export function resizedText(text: string, from: { rect: Rect; size: number }, handle: string, to: Rect, page: Size): { rect: Rect; size: number } {
  const inner = Math.max(1, from.rect.w - 2 * TEXT_PAD);
  const turns = handle.length === 2;
  const size = turns ? Math.round(Math.max(LEAST_SIZE, Math.min(MOST_SIZE, (from.size * (to.w - 2 * TEXT_PAD)) / inner)) * 100) / 100 : from.size;
  const room = turns ? (inner * size) / from.size : Math.max(size, LEAST_WIDTH, to.w - 2 * TEXT_PAD);
  const w = room + 2 * TEXT_PAD;
  const h = linesOf(text, size, room).length * size * LINE + 2 * TEXT_PAD;
  const x = handle.includes("w") ? from.rect.x + from.rect.w - w : from.rect.x;
  const y = handle.includes("n") ? from.rect.y + from.rect.h - h : from.rect.y;
  return { rect: { x: Math.max(0, x), y: Math.max(0, Math.min(y, page.h - h)), w, h }, size };
}

export function shapesOf(text: string, lines: readonly TypedLine[], size: number, zoom: number, at: Point, scale = 2): number[][][] | null {
  const shapes: number[][][] = [];
  const snap = (value: number, steps: number) => Math.round(value * scale * steps) / (scale * steps);
  const em = (size * zoom) / 1000;
  const round = (value: number) => Math.round(value * 100) / 100;
  for (const [row, line] of lines.entries()) {
    let x = (at.x + TEXT_PAD) * zoom;
    const y = snap((at.y + TEXT_PAD + (row * LINE + RISE) * size) * zoom, 1);
    for (const char of text.slice(line.start, line.end)) {
      const glyph = glyphOf(char);
      if (!glyph) return null;
      const points: number[][] = [];
      const left = snap(x, 4);
      for (let i = 0; i + 1 < glyph.outline.length; i += 2) points.push([round(left + glyph.outline[i] * em), round(y + glyph.outline[i + 1] * em)]);
      if (points.length) shapes.push(points);
      x += glyph.width * em;
    }
  }
  return shapes;
}

export function startAt(point: Point, size: number, page: Size): Point {
  return { x: Math.max(0, Math.min(page.w - LEAST_ROOM, point.x - TEXT_PAD)), y: Math.max(0, Math.min(page.h - size * LINE - 2 * TEXT_PAD, point.y - TEXT_PAD - (size * LINE) / 2)) };
}

export function guessedSize(rect: Rect, text: string): number {
  const rows = Math.max(1, text.split("\n").length);
  return Math.max(6, Math.min(96, Math.round((rect.h - 2 * TEXT_PAD) / (rows * LINE))));
}

export function selectedText(typed: Typed): string {
  return typed.text.slice(Math.min(typed.caret, typed.anchor), Math.max(typed.caret, typed.anchor));
}

export function insert(typed: Typed, words: string): Typed {
  const [from, to] = [Math.min(typed.caret, typed.anchor), Math.max(typed.caret, typed.anchor)];
  const caret = from + words.length;
  return { text: typed.text.slice(0, from) + words + typed.text.slice(to), caret, anchor: caret };
}

const lastOf = (text: string, at: number): number => (at <= 0 ? 0 : at - ([...text.slice(Math.max(0, at - 2), at)].at(-1)?.length ?? 1));
const nextOf = (text: string, at: number): number => (at >= text.length ? text.length : at + String.fromCodePoint(text.codePointAt(at) ?? 32).length);

function wordEdge(text: string, at: number, step: -1 | 1): number {
  const blank = (index: number) => /\s/.test(text[index] ?? "");
  let to = at;
  if (step < 0) {
    while (to > 0 && blank(to - 1)) to--;
    while (to > 0 && !blank(to - 1)) to--;
    return to;
  }
  while (to < text.length && blank(to)) to++;
  while (to < text.length && !blank(to)) to++;
  return to;
}

export function typeStroke(typed: Typed, stroke: Stroke, size: number, room: number, mac = true): Typed | null {
  const { text, caret, anchor } = typed;
  const { shift, control, platform } = stroke.modifiers;
  const alt = stroke.modifiers.alt || (!mac && control);
  const key = stroke.key.toLowerCase();
  const lines = linesOf(text, size, room);
  const row = lineOfCaret(lines, caret);
  const go = (to: number): Typed => ({ text, caret: to, anchor: shift ? anchor : to });
  const cut = (to: number): Typed => insert(caret === anchor ? { text, caret, anchor: to } : typed, "");
  const beside = (step: -1 | 1): number => {
    if (platform || (control && key.startsWith(step < 0 ? "left" : "right") && !alt)) return step < 0 ? lines[row].start : lines[row].end;
    return alt ? wordEdge(text, caret, step) : step < 0 ? lastOf(text, caret) : nextOf(text, caret);
  };
  switch (key) {
    case "enter":
    case "return":
      return insert(typed, "\n");
    case "backspace":
      return cut(platform ? lines[row].start : alt ? wordEdge(text, caret, -1) : lastOf(text, caret));
    case "delete":
      return cut(alt ? wordEdge(text, caret, 1) : nextOf(text, caret));
    case "left":
    case "arrowleft":
      return !shift && !alt && !platform && caret !== anchor ? go(Math.min(caret, anchor)) : go(beside(-1));
    case "right":
    case "arrowright":
      return !shift && !alt && !platform && caret !== anchor ? go(Math.max(caret, anchor)) : go(beside(1));
    case "up":
    case "arrowup":
    case "down":
    case "arrowdown": {
      const step = key.endsWith("up") ? -1 : 1;
      if (platform || row + step < 0 || row + step >= lines.length) return go(step < 0 ? 0 : text.length);
      const spot = caretSpot(text, lines, caret, size);
      return go(caretNear(text, lines, size, { x: spot.x, y: spot.y + (step + 0.5) * size * LINE }));
    }
    case "home":
      return go(lines[row].start);
    case "end":
      return go(lines[row].end);
    case "tab":
      return null;
  }
  if (platform || control) return (key === "a" ? { text, caret: text.length, anchor: 0 } : null);
  const char = key === "space" ? " " : stroke.keyChar;
  return char && !/[\u0000-\u001f\u007f\uf700-\uf8ff]/.test(char) ? insert(typed, char) : null;
}
