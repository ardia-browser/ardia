import { wrappedLines } from "./notes.ts";
import { isPicture } from "./parse.ts";
import type { FlowBlock } from "./types.ts";

export const READ_INSET = 60;
export const READ_CLEARANCE = 12;
export const READ_PROBE = 48;
export const READ_FOOT = 80;
export const MEASURE_TAIL = 4000;
export const PAGE_RULE = 48;
export const READ_COLUMN = 660;
export const READ_PAD = 32;
export const READ_TOP = 32;
export const READ_GAP = 16;
export const NUMBER_ROOM = 52;
export const STACK_WIDTH = 148;

const PILL = 36;
const PILL_CLEAR = READ_INSET + 4;
const TITLE_ROOM = 24;
const FORMULA_MOST = 2.4;

export type Box = { x: number; y: number; width: number; height: number };
export type PillPlace = { x: number; y: number; stacked: boolean };

export function readColumn(width: number): number {
  return width > 0 ? Math.min(READ_COLUMN, Math.max(120, width - 2 * READ_PAD)) : READ_COLUMN;
}

export function readPill(box: Box, view: { width: number; height: number }, scrollTop: number, width: number, stackHeight: number): PillPlace | null {
  const column = readColumn(view.width);
  const left = (view.width - column) / 2;
  const top = READ_INSET + READ_TOP + box.y - scrollTop;
  if (top + box.height < READ_INSET || top > view.height) return null;
  if (left >= STACK_WIDTH + 28) return { x: left + column + 16, y: Math.max(PILL_CLEAR, Math.min(view.height - stackHeight - 12, top - 4)), stacked: true };
  const lowest = view.height - PILL - 12;
  const middle = left + box.x + box.width / 2;
  const x = Math.max(8, Math.min(view.width - width - 8, middle - width / 2));
  const above = top - PILL - 8;
  const below = top + box.height + 8;
  return { x, y: Math.min(lowest, above >= PILL_CLEAR ? above : below <= lowest ? below : PILL_CLEAR), stacked: false };
}

export function measuredHeight(contentHeight: number): number | null {
  const high = contentHeight - MEASURE_TAIL;
  return Number.isFinite(high) && high > 0 ? high : null;
}

export function blockLook(block: FlowBlock, size: number): { size: number; line: number; before: number } {
  if (block.kind === "heading") {
    const level = Math.max(1, block.level || 1);
    return level === 1 ? { size: size * 1.5, line: 1.25, before: 28 } : level === 2 ? { size: size * 1.25, line: 1.25, before: 24 } : { size: size * 1.08, line: 1.3, before: 12 };
  }
  if (block.kind === "code") return { size: size * 0.85, line: 1.5, before: 0 };
  if (block.kind === "caption" || block.kind === "footnote") return { size: size * 0.82, line: 1.5, before: 0 };
  return { size, line: 1.625, before: 0 };
}

export function pictureSize(block: FlowBlock, size: number, body: number, column: number): { w: number; h: number } {
  const rect = block.rect ?? { w: 1, h: 1 };
  const room = block.kind === "formula" && block.number ? column - 2 * NUMBER_ROOM : column;
  const zoom = Math.min(FORMULA_MOST, size / Math.max(4, body), room / rect.w);
  return { w: Math.round(rect.w * zoom), h: Math.round(rect.h * zoom) };
}

function blockHeight(block: FlowBlock, size: number, body: number, column: number): number {
  const look = blockLook(block, size);
  return READ_GAP + look.before + (isPicture(block) ? pictureSize(block, size, body, column).h : wrappedLines(block.text, column, look.size) * look.size * look.line);
}

export function estimatePage(title: string | null, blocks: ReadonlyArray<FlowBlock>, size: number, body: number, column: number): number {
  let y = title === null ? PAGE_RULE + READ_GAP : READ_TOP + wrappedLines(title, column, size * 1.9) * size * 1.9 * 1.25 + TITLE_ROOM + READ_GAP;
  for (const block of blocks) if (block.kind !== "title") y += blockHeight(block, size, body, column);
  return y;
}

export function firstLeafTop(blocks: ReadonlyArray<FlowBlock>, size: number, body: number, column: number): number {
  let y = PAGE_RULE + READ_GAP - READ_TOP;
  for (const block of blocks) {
    if (!isPicture(block)) return y + blockLook(block, size).before;
    y += blockHeight(block, size, body, column);
  }
  return y;
}
