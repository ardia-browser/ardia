import type { TextPage } from "./anchor.ts";
import type { Point, Rect } from "./layout.ts";
import { unionRect } from "./marks.ts";

type Line = TextPage["lines"][number];

function lineNear(text: TextPage, point: Point): Line | null {
  let best: Line | null = null;
  let away = true;
  let far = Infinity;
  for (const line of text.lines) {
    const { x, y, w, h } = line.rect;
    const dy = point.y < y ? y - point.y : point.y > y + h ? point.y - y - h : 0;
    const dx = point.x < x ? x - point.x : point.x > x + w ? point.x - x - w : 0;
    const reach = dy * 4 + dx + 0.01 * Math.abs(point.y - (y + h / 2));
    if (best && (dy > 0 ? !away || reach >= far : !away && reach >= far)) continue;
    best = line;
    away = dy > 0;
    far = reach;
  }
  return best;
}

export function caretAt(text: TextPage, point: Point): number {
  const line = lineNear(text, point);
  if (!line) return 0;
  let best = line.start;
  let far = Infinity;
  for (let index = line.start; index < line.end; index++) {
    const { x, w } = text.chars[index].rect;
    const middle = x + w / 2;
    const reach = Math.abs(point.x - middle);
    if (reach >= far) continue;
    far = reach;
    best = (line.rtl ? point.x < middle : point.x > middle) ? index + 1 : index;
  }
  return best;
}

export function rangeRects(text: TextPage, start: number, end: number): Rect[] {
  return text.lines.flatMap((line) => {
    const from = Math.max(line.start, start);
    const to = Math.min(line.end, end);
    const rect = from < to ? unionRect(text.chars.slice(from, to).map((char) => char.rect).filter((entry) => entry.w > 0 || entry.h > 0)) : null;
    return rect ? [rect] : [];
  });
}

export function rangeText(text: TextPage, start: number, end: number): string {
  return text.lines
    .filter((line) => line.start < end && line.end > start)
    .map((line) => text.chars.slice(Math.max(line.start, start), Math.min(line.end, end)).map((char) => char.text).join(""))
    .join("\n");
}
