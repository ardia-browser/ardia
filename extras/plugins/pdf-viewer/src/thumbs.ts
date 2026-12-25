import { partitionPoint } from "./layout.ts";
import type { Size } from "./layout.ts";

export const THUMB_WIDTH = 156;
export const THUMB_FRAME = 8;
export const THUMB_LABEL = 20;
export const THUMB_GAP = 16;
export const THUMB_TOP = 16;
export const MAX_SPACER = 90_000;

const OVERSCAN = 240;

export function thumbHeight(size: Size): number {
  return Math.round((THUMB_WIDTH * size.h) / Math.max(1, size.w));
}

export function thumbPitch(height: number): number {
  return height + THUMB_FRAME + THUMB_LABEL + THUMB_GAP;
}

export type Stack = { count: number; tops: Float64Array };
export type Window = { from: number; to: number; before: number; after: number };

export function stackOf(count: number, height: (index: number) => number): Stack {
  const tops = new Float64Array(count + 1);
  for (let i = 0; i < count; i++) tops[i + 1] = tops[i] + height(i);
  return { count, tops };
}

export function stackWindow(stack: Stack, scrollTop: number, viewHeight: number, slack = OVERSCAN): Window {
  const { count, tops } = stack;
  if (!count) return { from: 0, to: 0, before: 0, after: 0 };
  const from = Math.min(count - 1, partitionPoint(count, (index) => tops[index + 1] <= scrollTop - slack));
  const to = Math.max(from + 1, partitionPoint(count, (index) => tops[index] < scrollTop + viewHeight + slack));
  return { from, to, before: tops[from], after: tops[count] - tops[to] };
}

const thumbStacks = new WeakMap<Size[], Stack>();

export function thumbStack(sizes: Size[]): Stack {
  const known = thumbStacks.get(sizes);
  if (known) return known;
  const stack = stackOf(sizes.length, (page) => thumbPitch(thumbHeight(sizes[page])));
  thumbStacks.set(sizes, stack);
  return stack;
}

export function gridWindow(count: number, columns: number, rowHeight: number, scrollTop: number, viewHeight: number): Window {
  const across = Math.max(1, columns);
  const rows = Math.ceil(count / across);
  const first = Math.max(0, Math.min(rows - 1, Math.floor((scrollTop - OVERSCAN) / rowHeight)));
  const last = Math.max(first + 1, Math.min(rows, Math.ceil((scrollTop + viewHeight + OVERSCAN) / rowHeight)));
  return { from: Math.max(0, first) * across, to: Math.min(count, last * across), before: Math.max(0, first) * rowHeight, after: Math.max(0, rows - last) * rowHeight };
}

export function spacers(height: number): number[] {
  const parts: number[] = [];
  for (let left = height; left > 0; left -= MAX_SPACER) parts.push(Math.min(left, MAX_SPACER));
  return parts;
}
