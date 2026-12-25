import type { Layout, Point } from "./layout.ts";
import { pageAtPoint, pageRect } from "./layout.ts";

export type DropKind = "image" | "pdf" | "other";

const IMAGES = new Set(["png", "jpg", "jpeg", "webp", "gif", "tif", "tiff", "heic", "heif"]);

export function extensionOf(path: string): string {
  const name = path.replace(/\\/g, "/").split("/").pop() ?? "";
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

export function dropKind(extension: string): DropKind {
  if (IMAGES.has(extension)) return "image";
  return extension === "pdf" ? "pdf" : "other";
}

export function dragKind(extensions: readonly string[]): DropKind {
  const kinds = extensions.map(dropKind);
  if (kinds.includes("image")) return "image";
  return kinds.includes("pdf") ? "pdf" : "other";
}

export function sortDrops(paths: readonly string[]): { images: string[]; pdfs: string[]; others: string[] } {
  const of = (kind: DropKind) => paths.filter((path) => dropKind(extensionOf(path)) === kind);
  return { images: of("image"), pdfs: of("pdf"), others: of("other") };
}

export function insertionAt(layout: Layout, point: Point): number {
  if (!layout.count) return 0;
  const page = pageAtPoint(layout, point);
  const rect = pageRect(layout, page);
  if (layout.arrange.perRow <= 1) return point.y < rect.y + rect.h / 2 ? page : page + 1;
  const left = point.x < rect.x + rect.w / 2;
  return left === layout.arrange.r2l ? page + 1 : page;
}

export function insertionLabel(at: number, count: number): string {
  if (at <= 0) return "Before page 1";
  if (at >= count) return `After page ${count}`;
  return `Between pages ${at} and ${at + 1}`;
}

export function insertionBar(layout: Layout, at: number): { x: number; y: number; w: number; h: number } | null {
  if (!layout.count) return null;
  const after = at > 0;
  const page = Math.min(layout.count - 1, after ? at - 1 : 0);
  const rect = pageRect(layout, page);
  if (layout.arrange.perRow <= 1) return { x: rect.x, y: after ? rect.y + rect.h + 4 : rect.y - 8, w: rect.w, h: 4 };
  const right = after !== layout.arrange.r2l;
  return { x: right ? rect.x + rect.w + 4 : rect.x - 8, y: rect.y, w: 4, h: rect.h };
}
