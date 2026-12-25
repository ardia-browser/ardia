import { arrowHead, boxOf, dashOf, dashed, hasEdges, innerRect, isStraight, outline, wireOutline } from "./draw.ts";
import type { MarkStyle, Pair, Sketch } from "./draw.ts";
import type { Point, Rect, Size } from "./layout.ts";
import { keepsStyle } from "./skills.ts";
import type { Edit, Skills } from "./skills.ts";

export type Op = { type: Edit } & Record<string, unknown>;

const LEAST_DASH = 0.05;

function cappedDash(dash: readonly number[], width: number): number[] {
  return dash.map((part, index) => (index % 2 ? part + width : Math.max(LEAST_DASH, part - width)));
}

function asInk(op: Op, path: readonly Pair[], closed: boolean, head: Pair[] | null): Op {
  const width = typeof op.width === "number" ? op.width : 2;
  const dash = Array.isArray(op.dash) ? (op.dash as number[]) : [];
  const strokes = dashed(path, cappedDash(dash, width), closed);
  const { page, color, opacity, contents } = op;
  return { type: "ink", page, strokes: head ? [...strokes, head] : strokes, color, width, opacity, ...(contents === undefined ? {} : { contents }) };
}

function shapeFor(op: Op, skills: Skills): Op {
  const kind = String(op.kind);
  const dashes = Array.isArray(op.dash) && op.dash.length > 0;
  if (skills.shapes.has(kind) && (keepsStyle(skills) || !dashes)) return op;
  if (kind === "polygon") return asInk(op, op.points as Pair[], true, null);
  if (kind === "line" || kind === "arrow") {
    const [from, to] = [op.start as Pair, op.end as Pair];
    return asInk(op, [from, to], false, kind === "arrow" ? arrowHead(from, to, Number(op.width) || 2) : null);
  }
  return asInk(op, outline(kind === "circle" ? "ellipse" : "rect", op.rect as Rect, "sharp"), true, null);
}

export function opsFor(op: Op, skills: Skills): Op[] {
  if (op.type === "shape") return [shapeFor(op, skills)];
  if (op.type === "deleteAnnots" && !skills.edits.has("deleteAnnots")) {
    return [...(op.indexes as number[])].sort((a, b) => b - a).map((index) => ({ type: "deleteAnnot", page: op.page, index }));
  }
  return [op];
}

export function markOp(page: number, style: MarkStyle, rect: Rect, contents = ""): Op | null {
  const said = contents ? { contents } : {};
  if (style.shape === "text") return contents ? { type: "freetext", page, rect, text: contents, fontSize: style.fontSize ?? 12, color: style.stroke, opacity: style.opacity } : null;
  if (style.shape === "ink" || style.shape === "polyline") return style.strokes.length ? { type: "ink", page, strokes: style.strokes, color: style.stroke, width: style.width, opacity: style.opacity, ...said } : null;
  const look = { page, color: style.stroke, width: style.width, opacity: style.opacity, dash: dashOf(style.line, style.width), ...said };
  if (style.shape === "polygon") {
    const [points] = style.strokes;
    return points && points.length > 2 ? { type: "shape", ...look, ...(style.fill ? { fillColor: style.fill } : {}), kind: "polygon", points, subject: "Polygon" } : null;
  }
  if (isStraight(style.shape)) {
    const [line] = style.strokes;
    return line && line.length > 1 ? { type: "shape", ...look, kind: style.shape, start: line[0], end: line[line.length - 1] } : null;
  }
  if (!hasEdges(style.shape) && style.shape !== "ellipse") return null;
  return { type: "shape", ...look, ...(style.fill ? { fillColor: style.fill } : {}), ...wireOutline(style.shape, innerRect(rect, style), style.edges) };
}

export function sketchLook(sketch: Sketch): MarkStyle {
  const { shape, from, to, style } = sketch;
  const strokes: Pair[][] = isStraight(shape) ? [[[from.x, from.y], [to.x, to.y]]] : [outline("rect", boxOf(from, to), "sharp")];
  return { ...style, shape, edges: hasEdges(shape) ? style.edges : "sharp", fontSize: null, strokes };
}

export function lookKey(page: number, rect: Rect): string {
  return [page, rect.x, rect.y, rect.w, rect.h].map((part) => Math.round(part * 2) / 2).join(":");
}

const SHARE_OF_PAGE = 0.6;

export function centeredRect(natural: Size, page: Size, at: Point): Rect {
  const scale = Math.min(1, (page.w * SHARE_OF_PAGE) / Math.max(1, natural.w), (page.h * SHARE_OF_PAGE) / Math.max(1, natural.h));
  const w = Math.max(8, Math.min(Math.max(8, page.w), natural.w * scale));
  const h = Math.max(8, Math.min(Math.max(8, page.h), natural.h * scale));
  return { x: Math.max(0, Math.min(Math.max(0, page.w - w), at.x - w / 2)), y: Math.max(0, Math.min(Math.max(0, page.h - h), at.y - h / 2)), w, h };
}

export function containedRect(natural: Size, frame: Rect): Rect {
  const scale = Math.min(frame.w / Math.max(1, natural.w), frame.h / Math.max(1, natural.h));
  const [w, h] = [natural.w * scale, natural.h * scale];
  return { x: frame.x + (frame.w - w) / 2, y: frame.y + (frame.h - h) / 2, w, h };
}
