import type { Point, Rect } from "./layout.ts";
import type { Tool } from "./types.ts";

export type ShapeTool = "rect" | "diamond" | "ellipse" | "arrow" | "line";
export type StrokeStyle = "solid" | "dashed" | "dotted";
export type Edges = "sharp" | "round";
export type Pair = [number, number];
export type DrawStyle = { stroke: string; fill: string; width: number; line: StrokeStyle; edges: Edges; opacity: number };
export type MarkStyle = { shape: string; stroke: string; fill: string; width: number; line: StrokeStyle; edges: Edges; opacity: number; fontSize: number | null; strokes: Pair[][] };

export const SHAPE_TOOLS: readonly ShapeTool[] = ["rect", "diamond", "ellipse", "arrow", "line"];
export const DRAW_TOOLS: readonly Tool[] = ["select", "hand", "rect", "diamond", "ellipse", "arrow", "line", "polygon", "ink", "marker", "text", "image", "eraser"];
export const LEAST_SHAPE = 4;

const CORNER_STEPS = 6;
const SUBJECTS: Record<string, { shape: string; edges: Edges }> = {
  Rectangle: { shape: "rect", edges: "sharp" },
  "Rounded Rectangle": { shape: "rect", edges: "round" },
  Diamond: { shape: "diamond", edges: "sharp" },
  "Rounded Diamond": { shape: "diamond", edges: "round" },
};

export function isShapeTool(tool: string): tool is ShapeTool {
  return (SHAPE_TOOLS as readonly string[]).includes(tool);
}

export function hasEdges(shape: string): boolean {
  return shape === "rect" || shape === "diamond";
}

export function hasFill(shape: string): boolean {
  return shape === "rect" || shape === "diamond" || shape === "ellipse" || shape === "polygon";
}

export function isStraight(shape: string): boolean {
  return shape === "arrow" || shape === "line";
}

export function boxOf(a: Point, b: Point): Rect {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
}

export function constrained(shape: ShapeTool, from: Point, to: Point): Point {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  if (isStraight(shape)) {
    const turn = Math.PI / 12;
    const angle = Math.round(Math.atan2(dy, dx) / turn) * turn;
    const length = Math.hypot(dx, dy);
    return { x: from.x + Math.cos(angle) * length, y: from.y + Math.sin(angle) * length };
  }
  const side = Math.max(Math.abs(dx), Math.abs(dy));
  return { x: from.x + side * (dx < 0 ? -1 : 1), y: from.y + side * (dy < 0 ? -1 : 1) };
}

export function clampPoint(point: Point, size: { w: number; h: number }): Point {
  return { x: Math.min(size.w, Math.max(0, point.x)), y: Math.min(size.h, Math.max(0, point.y)) };
}

export function dashOf(line: StrokeStyle, width: number): number[] {
  if (line === "dashed") return [Math.max(6, width * 3), Math.max(4, width * 2)];
  return line === "dotted" ? [Math.max(1, width * 0.9), Math.max(3, width * 1.8)] : [];
}

export function lineOf(dash: readonly number[], width: number): StrokeStyle {
  if (!dash.length) return "solid";
  return dash[0] < Math.max(2, width * 1.5) ? "dotted" : "dashed";
}

function corner(before: Pair, at: Pair, after: Pair, reach: number): Pair[] {
  const toward = (to: Pair): Pair => {
    const length = Math.hypot(to[0] - at[0], to[1] - at[1]) || 1;
    const step = Math.min(reach, length / 2) / length;
    return [at[0] + (to[0] - at[0]) * step, at[1] + (to[1] - at[1]) * step];
  };
  const start = toward(before);
  const end = toward(after);
  return Array.from({ length: CORNER_STEPS + 1 }, (_, step) => {
    const t = step / CORNER_STEPS;
    const u = 1 - t;
    return [u * u * start[0] + 2 * u * t * at[0] + t * t * end[0], u * u * start[1] + 2 * u * t * at[1] + t * t * end[1]] as Pair;
  });
}

export function outline(shape: string, rect: Rect, edges: Edges): Pair[] {
  const { x, y, w, h } = rect;
  if (shape === "ellipse") {
    return Array.from({ length: 64 }, (_, step) => {
      const angle = (step / 64) * Math.PI * 2;
      return [x + w / 2 + (Math.cos(angle) * w) / 2, y + h / 2 + (Math.sin(angle) * h) / 2] as Pair;
    });
  }
  const corners: Pair[] =
    shape === "diamond"
      ? [
          [x + w / 2, y],
          [x + w, y + h / 2],
          [x + w / 2, y + h],
          [x, y + h / 2],
        ]
      : [
          [x, y],
          [x + w, y],
          [x + w, y + h],
          [x, y + h],
        ];
  if (edges === "sharp") return corners;
  const reach = Math.min(32, Math.min(w, h) * 0.25);
  return corners.flatMap((at, index) => corner(corners[(index + 3) % 4], at, corners[(index + 1) % 4], reach));
}

export function arrowHead(from: Pair, to: Pair, width: number): Pair[] {
  const length = Math.hypot(from[0] - to[0], from[1] - to[1]) || 1;
  const ux = (from[0] - to[0]) / length;
  const uy = (from[1] - to[1]) / length;
  const reach = headLength(width);
  const cos = Math.cos(Math.PI / 6);
  const sin = Math.sin(Math.PI / 6);
  return [
    [to[0] + reach * (ux * cos - uy * sin), to[1] + reach * (ux * sin + uy * cos)],
    to,
    [to[0] + reach * (ux * cos + uy * sin), to[1] + reach * (-ux * sin + uy * cos)],
  ];
}

export function headLength(width: number): number {
  return Math.max(8, width * 4);
}

export function dashed(points: readonly Pair[], dash: readonly number[], closed = false): Pair[][] {
  const path = closed && points.length ? [...points, points[0]] : [...points];
  if (!dash.length || path.length < 2) return [path];
  const pieces: Pair[][] = [];
  let index = 0;
  let left = dash[0];
  let piece: Pair[] | null = [path[0]];
  for (let i = 1; i < path.length; i++) {
    let at = path[i - 1];
    let rest = Math.hypot(path[i][0] - at[0], path[i][1] - at[1]);
    while (rest > left) {
      const share = left / rest;
      at = [at[0] + (path[i][0] - at[0]) * share, at[1] + (path[i][1] - at[1]) * share];
      rest -= left;
      if (piece) {
        piece.push(at);
        pieces.push(piece);
        piece = null;
      } else {
        piece = [at];
      }
      index = (index + 1) % dash.length;
      left = dash[index];
      if (pieces.length > 1200) return pieces;
    }
    left -= rest;
    if (piece) piece.push(path[i]);
  }
  if (piece && piece.length > 1) pieces.push(piece);
  return pieces;
}

export type Sketch = { shape: string; from: Point; to: Point; style: DrawStyle };

export function wireShape(page: number, sketch: Sketch): Record<string, unknown> {
  const { shape, from, to, style } = sketch;
  const look = { page, color: style.stroke, width: style.width, opacity: style.opacity, dash: dashOf(style.line, style.width) };
  if (isStraight(shape)) return { ...look, kind: shape, start: [from.x, from.y], end: [to.x, to.y] };
  const rect = boxOf(from, to);
  return { ...look, ...(style.fill ? { fillColor: style.fill } : {}), ...wireOutline(shape, rect, style.edges) };
}

export function wireOutline(shape: string, rect: Rect, edges: Edges): Record<string, unknown> {
  if (shape === "ellipse") return { kind: "circle", rect };
  const subject = Object.keys(SUBJECTS).find((name) => SUBJECTS[name].shape === shape && SUBJECTS[name].edges === edges);
  if (shape === "rect" && edges === "sharp") return { kind: "rect", rect, subject };
  return { kind: "polygon", points: outline(shape, rect, edges), subject };
}

export function namedShape(kind: string, subject: string | null): { shape: string; edges: Edges } {
  const known = (kind === "polygon" || kind === "rect") && subject !== null && Object.prototype.hasOwnProperty.call(SUBJECTS, subject);
  if (known) return SUBJECTS[subject];
  return { shape: kind, edges: "sharp" };
}

export function extentOf(points: readonly Pair[]): Rect {
  const xs = points.map(([x]) => x);
  const ys = points.map(([, y]) => y);
  const x = Math.min(...xs);
  const y = Math.min(...ys);
  return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
}

export type Handle = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w" | "from" | "to";

const CORNERS: readonly Handle[] = ["nw", "ne", "se", "sw"];
const SIDES: readonly Handle[] = ["n", "e", "s", "w"];

export function handlesFor(kind: string, straight: boolean): readonly Handle[] {
  if (straight) return ["from", "to"];
  if (kind === "image" || kind === "signature" || kind === "stamp") return CORNERS;
  if (kind === "freetext") return [...CORNERS, "e", "w"];
  return [...CORNERS, ...SIDES];
}

export function handlePoint(rect: Rect, handle: Handle, ends: readonly Pair[] = []): Point {
  if (handle === "from" || handle === "to") {
    const [x, y] = ends[handle === "from" ? 0 : ends.length - 1] ?? [rect.x, rect.y];
    return { x, y };
  }
  const x = handle.includes("w") ? rect.x : handle.includes("e") ? rect.x + rect.w : rect.x + rect.w / 2;
  const y = handle.includes("n") ? rect.y : handle.includes("s") ? rect.y + rect.h : rect.y + rect.h / 2;
  return { x, y };
}

export function showsHandle(handle: Handle, rect: Rect, least: number, all: readonly Handle[]): boolean {
  if (!SIDES.includes(handle)) return true;
  return all.includes("n") ? Math.min(rect.w, rect.h) >= least : rect.w >= least;
}

export function handleAt(rect: Rect, handles: readonly Handle[], ends: readonly Pair[], point: Point, reach: number): Handle | null {
  let best: Handle | null = null;
  let near = reach;
  for (const handle of handles) {
    if (!showsHandle(handle, rect, reach * 3, handles)) continue;
    const at = handlePoint(rect, handle, ends);
    const off = Math.max(Math.abs(at.x - point.x), Math.abs(at.y - point.y));
    if (off <= near) {
      best = handle;
      near = off;
    }
  }
  return best;
}

export function resizedRect(rect: Rect, handle: Handle, dx: number, dy: number, keepShape: boolean, size: { w: number; h: number }): Rect {
  const least = 6;
  let x0 = rect.x;
  let y0 = rect.y;
  let x1 = rect.x + rect.w;
  let y1 = rect.y + rect.h;
  if (handle.includes("w")) x0 = Math.max(0, Math.min(x1 - least, x0 + dx));
  if (handle.includes("e")) x1 = Math.min(size.w, Math.max(x0 + least, x1 + dx));
  if (handle.includes("n")) y0 = Math.max(0, Math.min(y1 - least, y0 + dy));
  if (handle.includes("s")) y1 = Math.min(size.h, Math.max(y0 + least, y1 + dy));
  if (keepShape && CORNERS.includes(handle)) {
    const roomX = handle.includes("w") ? rect.x + rect.w : size.w - rect.x;
    const roomY = handle.includes("n") ? rect.y + rect.h : size.h - rect.y;
    const grown = Math.max((x1 - x0) / Math.max(1, rect.w), (y1 - y0) / Math.max(1, rect.h));
    const scale = Math.min(roomX / Math.max(1, rect.w), roomY / Math.max(1, rect.h), Math.max(grown, least / Math.max(1, Math.min(rect.w, rect.h))));
    if (handle.includes("w")) x0 = x1 - rect.w * scale;
    else x1 = x0 + rect.w * scale;
    if (handle.includes("n")) y0 = y1 - rect.h * scale;
    else y1 = y0 + rect.h * scale;
  }
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

export function mapped(points: readonly Pair[], from: Rect, to: Rect): Pair[] {
  const sx = to.w / Math.max(1e-6, from.w);
  const sy = to.h / Math.max(1e-6, from.h);
  return points.map(([x, y]) => [to.x + (x - from.x) * sx, to.y + (y - from.y) * sy]);
}

export function innerRect(outer: Rect, style: Pick<MarkStyle, "width" | "strokes">): Rect {
  const points = style.strokes.flat();
  if (points.length) return extentOf(points);
  const pad = Math.min(style.width / 2, outer.w / 2, outer.h / 2);
  return { x: outer.x + pad, y: outer.y + pad, w: outer.w - 2 * pad, h: outer.h - 2 * pad };
}
