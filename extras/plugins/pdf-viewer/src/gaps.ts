import { insertionBar } from "./drops.ts";
import { GAP } from "./layout.ts";
import type { Layout, Rect } from "./layout.ts";
import { THUMB_FRAME, THUMB_GAP, THUMB_WIDTH } from "./thumbs.ts";
import type { Stack } from "./thumbs.ts";

export type Gap = { id: string; at: number; zone: Rect; upright: boolean };

export const GAP_ZONE = GAP;
export const GAP_INTENT_MS = 90;

export function pageGaps(layout: Layout, from: number, to: number): Gap[] {
  const upright = layout.arrange.perRow > 1;
  const gaps: Gap[] = [];
  for (let at = from; at <= Math.min(to, layout.count); at++) {
    const bar = insertionBar(layout, at);
    if (!bar) continue;
    const zone = upright ? { ...bar, x: bar.x + (bar.w - GAP_ZONE) / 2, w: GAP_ZONE } : { ...bar, y: bar.y + (bar.h - GAP_ZONE) / 2, h: GAP_ZONE };
    gaps.push({ id: `page-gap-${at}`, at, zone, upright });
  }
  return gaps;
}

export function thumbGaps(stack: Stack, from: number, to: number): Gap[] {
  const gaps: Gap[] = [];
  for (let at = from; at <= Math.min(to, stack.count); at++) {
    gaps.push({ id: `thumb-gap-${at}`, at, zone: { x: 0, y: stack.tops[at] - stack.tops[from] - THUMB_GAP, w: THUMB_WIDTH + THUMB_FRAME, h: THUMB_GAP }, upright: false });
  }
  return gaps;
}
