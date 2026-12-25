import { innerRect, isStraight, outline } from "./draw.ts";
import type { MarkStyle, Pair } from "./draw.ts";
import type { Point, Rect } from "./layout.ts";
import type { Annot } from "./types.ts";

const TEXT_MARKS = new Set(["highlight", "underline", "strikeout", "squiggly"]);
const PINS = new Set(["note", "text"]);
const DRAWN = new Set(["ink", "line", "square", "circle", "polygon", "polyline", "shape"]);
const PLACED = new Set(["signature", "stamp", "image", "freetext"]);
const SHAPES = new Set(["line", "square", "circle", "polygon", "polyline", "shape"]);
const SILENT = new Set(["link", "widget", "popup"]);
const REACH = 8;
const SEE_THROUGH = 0.98;

export type Hit = "edge" | "body" | "maybe";
export type LookOf = (annot: Annot) => MarkStyle | null;

export function isPin(kind: string): boolean {
  return PINS.has(kind);
}

export function isTextMark(kind: string): boolean {
  return TEXT_MARKS.has(kind);
}

export function isListed(kind: string): boolean {
  return !SILENT.has(kind);
}

export function isDrawn(kind: string): boolean {
  return DRAWN.has(kind);
}

export function isShape(kind: string): boolean {
  return SHAPES.has(kind);
}

export function canRecolor(kind: string): boolean {
  return TEXT_MARKS.has(kind) || DRAWN.has(kind) || PINS.has(kind) || kind === "freetext";
}

export function canHoldNote(kind: string): boolean {
  return TEXT_MARKS.has(kind) || DRAWN.has(kind) || PINS.has(kind);
}

export function canMove(kind: string): boolean {
  return PLACED.has(kind) || DRAWN.has(kind);
}

export function canResize(kind: string): boolean {
  return PLACED.has(kind) || DRAWN.has(kind);
}

export function grabsAtOnce(kind: string): boolean {
  return PLACED.has(kind);
}

export function hasNote(annot: Annot): boolean {
  return isPin(annot.kind) || (canHoldNote(annot.kind) && annot.contents.trim().length > 0);
}

export function inside(point: Point, rect: Rect, slack = 0): boolean {
  return point.x >= rect.x - slack && point.x <= rect.x + rect.w + slack && point.y >= rect.y - slack && point.y <= rect.y + rect.h + slack;
}

export function overlaps(a: Rect, b: Rect): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y + a.h * 0.25 < b.y + b.h && b.y < a.y + a.h * 0.75;
}

export function unionRect(rects: readonly Rect[]): Rect | null {
  if (!rects.length) return null;
  const x0 = Math.min(...rects.map((r) => r.x));
  const y0 = Math.min(...rects.map((r) => r.y));
  const x1 = Math.max(...rects.map((r) => r.x + r.w));
  const y1 = Math.max(...rects.map((r) => r.y + r.h));
  return { x: x0, y: y0, w: Math.max(1, x1 - x0), h: Math.max(1, y1 - y0) };
}

function toSegment(point: Point, [ax, ay]: Pair, [bx, by]: Pair): number {
  const [dx, dy] = [bx - ax, by - ay];
  const long = dx * dx + dy * dy;
  const t = long ? Math.max(0, Math.min(1, ((point.x - ax) * dx + (point.y - ay) * dy) / long)) : 0;
  return Math.hypot(point.x - ax - t * dx, point.y - ay - t * dy);
}

function toPath(point: Point, path: readonly Pair[], closed: boolean): number {
  if (path.length === 1) return toSegment(point, path[0], path[0]);
  let least = Number.POSITIVE_INFINITY;
  for (let at = closed ? 0 : 1; at < path.length; at++) least = Math.min(least, toSegment(point, path[(at || path.length) - 1], path[at]));
  return least;
}

function encloses(path: readonly Pair[], { x, y }: Point): boolean {
  let within = false;
  for (let at = 0, before = path.length - 1; at < path.length; before = at++) {
    const [[ax, ay], [bx, by]] = [path[at], path[before]];
    if (ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax) within = !within;
  }
  return within;
}

const isOpen = (shape: string) => shape === "ink" || shape === "polyline" || isStraight(shape);

function pathsOf(look: MarkStyle, rect: Rect): readonly (readonly Pair[])[] {
  return isOpen(look.shape) || look.shape === "polygon" ? look.strokes : [outline(look.shape, innerRect(rect, look), look.edges)];
}

export function hitOf(annot: Annot, point: Point, zoom: number, look: MarkStyle | null = null): Hit | null {
  const reach = REACH / Math.max(0.25, zoom);
  if (isTextMark(annot.kind) || isPin(annot.kind)) return annot.rects.some((rect) => inside(point, rect, 1)) ? "body" : null;
  const bounds = unionRect(annot.rects);
  if (!bounds || !inside(point, bounds, isDrawn(annot.kind) ? reach : 0)) return null;
  if (!isDrawn(annot.kind)) return "body";
  if (look && look.shape !== "text") {
    const paths = pathsOf(look, bounds);
    const closed = !isOpen(look.shape);
    if (paths.some((path) => toPath(point, path, closed) <= look.width / 2 + reach)) return "edge";
    return look.fill && closed && paths.some((path) => encloses(path, point)) ? "body" : null;
  }
  if (annot.kind !== "square" && annot.kind !== "circle") return "body";
  const path = outline(annot.kind === "circle" ? "ellipse" : "rect", bounds, "sharp");
  return toPath(point, path, true) <= reach ? "edge" : encloses(path, point) ? "maybe" : null;
}

function covers(annot: Annot, look: MarkStyle | null, hit: Hit): boolean {
  return hit === "body" && !!look?.fill && look.opacity >= SEE_THROUGH && isDrawn(annot.kind);
}

export function annotsAt(annots: readonly Annot[], page: number, point: Point, zoom: number, accept: (annot: Annot) => boolean = () => true, lookOf: LookOf = () => null): Annot[] {
  const hits: Array<{ annot: Annot; area: number; order: number; hit: Hit }> = [];
  for (let order = annots.length - 1; order >= 0; order--) {
    const annot = annots[order];
    if (annot.page !== page || !isListed(annot.kind) || !accept(annot)) continue;
    const look = isDrawn(annot.kind) ? lookOf(annot) : null;
    const hit = hitOf(annot, point, zoom, look);
    if (!hit) continue;
    const bounds = unionRect(annot.rects) ?? { x: 0, y: 0, w: 1, h: 1 };
    const area = isPin(annot.kind) ? 0 : isTextMark(annot.kind) ? annot.rects.reduce((sum, rect) => sum + rect.w * rect.h, 0) : bounds.w * bounds.h;
    hits.push({ annot, area, order, hit });
    if (covers(annot, look, hit)) break;
  }
  const last = (hit: Hit) => (hit === "maybe" ? 1 : 0);
  return hits.sort((a, b) => last(a.hit) - last(b.hit) || a.area - b.area || b.order - a.order).map((entry) => entry.annot);
}

export function meet(a: Rect, b: Rect): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

export function annotAt(annots: readonly Annot[], page: number, point: Point, zoom: number, accept?: (annot: Annot) => boolean, lookOf?: LookOf): Annot | null {
  return annotsAt(annots, page, point, zoom, accept, lookOf)[0] ?? null;
}

function moved(index: number, removed: readonly number[]): number {
  return index - removed.filter((gone) => gone < index).length;
}

export function withoutAnnots(annots: readonly Annot[], page: number, removed: readonly number[]): Annot[] {
  return annots
    .filter((annot) => annot.page !== page || !removed.includes(annot.index))
    .map((annot) => {
      if (annot.page !== page) return annot;
      const index = moved(annot.index, removed);
      return { ...annot, index, id: `${page}:${index}`, replies: annot.replies.filter((reply) => !removed.includes(reply)).map((reply) => moved(reply, removed)) };
    });
}

export function shiftedId(id: string, page: number, removed: readonly number[]): string | null {
  const [at, index] = id.split(":").map(Number);
  if (at !== page || !Number.isInteger(index)) return id;
  return removed.includes(index) ? null : `${page}:${moved(index, removed)}`;
}
