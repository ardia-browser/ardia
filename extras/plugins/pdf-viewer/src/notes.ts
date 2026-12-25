import type { Layout, Point, Rect } from "./layout.ts";
import { pageRect, rectToView } from "./layout.ts";
import { hasNote, isPin } from "./marks.ts";
import type { Annot, Draft } from "./types.ts";

export const CARD_WIDTH = 216;
export const CARD_GAP = 8;
export const CARD_EDGE = 12;
export const POPOVER_WIDTH = 300;
export const NOTE_LINE = 17;
export const QUIET_LINES = 3;
export const OPEN_LINES = 12;
export const MARKER = 16;
const MARKER_INSET = 6;
const CARD_PAD = 20;
const CARD_HEAD = 28;
const THREAD_LINE = 18;
export const THREAD_MOST = 4;
const EDIT_CHROME = 64;
const EDIT_ROWS = 3;
const EDIT_MOST = 10;
const TOP_CLEARANCE = 58;

const NARROW = /[iljtfrI.,;:'"!|()[\] ]/;
const WIDE = /[mwMW@%&]/;
const FULL = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe4f\uff00-\uff60\u{1f300}-\u{1faff}]/u;

function advance(char: string, size: number): number {
  if (FULL.test(char)) return size;
  if (WIDE.test(char)) return size * 0.86;
  if (NARROW.test(char)) return size * 0.32;
  return size * (char >= "A" && char <= "Z" ? 0.68 : 0.56);
}

export function wrappedLines(text: string, width: number, size: number): number {
  let lines = 0;
  for (const paragraph of text.split("\n")) {
    lines++;
    let used = 0;
    for (const word of paragraph.split(/(?<= )/)) {
      let length = 0;
      for (const char of word) length += advance(char, size);
      if (used > 0 && used + length > width) {
        lines++;
        used = 0;
      }
      while (length > width) {
        lines++;
        length -= width;
      }
      used += length;
    }
  }
  return lines;
}

export type NoteState = "quiet" | "open" | "editing";

export function noteLines(text: string, state: NoteState, width = CARD_WIDTH - 24): number {
  const lines = wrappedLines(text.trim() || " ", width, 12);
  return Math.min(lines, state === "quiet" ? QUIET_LINES : OPEN_LINES);
}

export function noteHeight(text: string, state: NoteState, width = CARD_WIDTH, pin = true, thread = 0): number {
  if (state === "editing") {
    const rows = Math.max(EDIT_ROWS, Math.min(EDIT_MOST, wrappedLines(text || " ", width - 50, 13)));
    return EDIT_CHROME + rows * 18 + (pin ? 30 : 0);
  }
  return CARD_PAD + CARD_HEAD + noteLines(text, state, width - 24) * NOTE_LINE + (state === "open" ? Math.min(THREAD_MOST, thread) * THREAD_LINE : 0);
}

export function markerRect(size: { w: number }, y: number): Rect {
  return { x: size.w - MARKER - MARKER_INSET, y: y - MARKER / 2, w: MARKER, h: MARKER };
}

export function spreadMarkers(rects: readonly Rect[]): Rect[] {
  let floor = -Infinity;
  return rects
    .map((rect, index) => ({ rect, index }))
    .sort((a, b) => a.rect.y - b.rect.y || a.index - b.index)
    .map(({ rect, index }) => {
      const y = Math.max(rect.y, floor);
      floor = y + rect.h + 3;
      return { rect: { ...rect, y }, index };
    })
    .sort((a, b) => a.index - b.index)
    .map((entry) => entry.rect);
}

export type Slot = { id: string; y: number; h: number };

export function stackCards(slots: readonly Slot[], active: string | null): Map<string, number> {
  const order = [...slots].sort((a, b) => a.y - b.y || (a.id < b.id ? -1 : 1));
  const placed = new Map<string, number>();
  const pivot = Math.max(0, order.findIndex((slot) => slot.id === active));
  let floor = -Infinity;
  for (let i = pivot; i < order.length; i++) {
    const y = Math.max(order[i].y, floor);
    placed.set(order[i].id, y);
    floor = y + order[i].h + CARD_GAP;
  }
  let ceiling = order.length ? placed.get(order[pivot].id) ?? 0 : 0;
  for (let i = pivot - 1; i >= 0; i--) {
    const y = Math.min(order[i].y, ceiling - CARD_GAP - order[i].h);
    placed.set(order[i].id, y);
    ceiling = y;
  }
  return placed;
}

export function placeBeside(anchor: Rect, size: { w: number; h: number }, view: Rect): Point {
  const room = 8;
  const gap = 10;
  const right = anchor.x + anchor.w + gap;
  const left = anchor.x - gap - size.w;
  const maxX = Math.max(view.x + room, view.x + view.w - room - size.w);
  const maxY = Math.max(view.y + room, view.y + view.h - room - size.h);
  const clampX = (x: number) => Math.min(maxX, Math.max(view.x + room, x));
  const clampY = (y: number) => Math.min(maxY, Math.max(view.y + room, y));
  if (right <= maxX) return { x: clampX(right), y: clampY(anchor.y) };
  if (left >= view.x + room) return { x: left, y: clampY(anchor.y) };
  const below = anchor.y + anchor.h + gap;
  if (below <= maxY) return { x: clampX(anchor.x), y: below };
  const above = anchor.y - gap - size.h;
  return { x: clampX(anchor.x), y: above >= view.y + room ? above : clampY(below) };
}

export function placeUnder(anchor: Rect, size: { w: number; h: number }, view: Rect): Point {
  const room = 8;
  const x = Math.min(Math.max(view.x + room, view.x + view.w - room - size.w), Math.max(view.x + room, anchor.x));
  const below = anchor.y + anchor.h + 8;
  const above = anchor.y - size.h - 8;
  if (below + size.h <= view.y + view.h - room) return { x, y: below };
  if (above >= view.y + room) return { x, y: above };
  return placeBeside(anchor, size, view);
}

export type NoteCard = { id: string; annot: Annot | null; page: number; state: NoteState; x: number; y: number; w: number; h: number; anchor: Rect; onText: boolean };
export type NoteBoard = { margin: boolean; cards: NoteCard[] };

export type BoardInput = {
  layout: Layout;
  annots: readonly Annot[];
  washed: (annot: Annot) => boolean;
  range: [number, number];
  scroll: Point;
  viewport: { width: number; height: number };
  covered: number;
  focused: string | null;
  draft: Draft | null;
};

export const NEW_NOTE = "new";

export function hasMargin(input: Pick<BoardInput, "layout" | "scroll" | "viewport" | "range">): boolean {
  const { layout, scroll, viewport, range } = input;
  if (layout.arrange.perRow !== 1 || viewport.width <= 0) return false;
  let edge = 0;
  for (let page = range[0]; page < range[1]; page++) edge = Math.max(edge, pageRect(layout, page).x + layout.sizes[page].w * layout.zoom);
  return scroll.x + viewport.width - edge >= CARD_WIDTH + 2 * CARD_EDGE;
}

export function noteBoard(input: BoardInput): NoteBoard {
  const { layout, annots, washed, range, scroll, viewport, covered, focused, draft } = input;
  const margin = hasMargin(input);
  const writing = draft?.kind === "note" ? draft : null;
  const active = writing ? writing.annotId ?? NEW_NOTE : focused;
  const left = Math.min(covered, Math.max(0, viewport.width - POPOVER_WIDTH - 24));
  const cards: NoteCard[] = [];
  const add = (id: string, annot: Annot | null, page: number, rects: readonly Rect[], onText: boolean) => {
    if (!rects.length) return;
    const right = Math.max(...rects.map((rect) => rect.x + rect.w));
    const bottom = margin ? rects[0].y + rects[0].h : Math.max(...rects.map((rect) => rect.y + rect.h));
    const rect = { x: rects[0].x, y: rects[0].y, w: Math.max(1, right - rects[0].x), h: Math.max(1, bottom - rects[0].y) };
    const state: NoteState = id === active ? (writing ? "editing" : "open") : "quiet";
    if (!margin && state === "quiet") return;
    const w = margin ? CARD_WIDTH : Math.min(POPOVER_WIDTH, Math.max(200, viewport.width - left - 16));
    const text = writing && id === active ? writing.text : annot?.contents ?? "";
    const anchor = rectToView(layout, page, rect);
    cards.push({ id, annot, page, state, x: 0, y: 0, w, h: noteHeight(text, state, w, !annot || isPin(annot.kind), annot?.thread.length ?? 0), anchor, onText });
  };
  for (const annot of annots) {
    const wanted = annot.id === active;
    if (annot.page < range[0] || annot.page >= range[1] || ((!hasNote(annot) || annot.resolved) && !wanted)) continue;
    add(annot.id, annot, annot.page, annot.rects, washed(annot));
  }
  if (writing && !writing.annotId) add(NEW_NOTE, null, writing.page, writing.rects.length ? writing.rects : [markerRect(layout.sizes[writing.page], writing.at.y)], writing.rects.length > 0);
  if (margin) {
    const placed = stackCards(cards.map((card) => ({ id: card.id, y: card.anchor.y - 4, h: card.h })), active);
    for (const card of cards) {
      const page = pageRect(layout, card.page);
      card.x = Math.min(scroll.x + viewport.width - CARD_WIDTH - CARD_EDGE, page.x + page.w + CARD_EDGE + 4);
      card.y = placed.get(card.id) ?? card.anchor.y;
    }
    return { margin, cards };
  }
  const view = { x: scroll.x + left, y: scroll.y + TOP_CLEARANCE, w: viewport.width - left, h: Math.max(120, viewport.height - TOP_CLEARANCE) };
  for (const card of cards) {
    const at = card.onText ? placeUnder(card.anchor, card, view) : placeBeside(card.anchor, card, view);
    card.x = at.x;
    card.y = at.y;
  }
  return { margin, cards };
}
