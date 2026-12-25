export const GAP = 12;
export const MIN_ZOOM = 0.1;
export const MAX_ZOOM = 16;
export const LABEL = 18;
export const TILE = 512;
export const COUNTS = [1, 2, 4, 8] as const;
export const ZOOM_STEPS = [0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5, 6, 8, 12, 16];

export type Size = { w: number; h: number };
export type Rect = { x: number; y: number; w: number; h: number };
export type Point = { x: number; y: number };
export type PerRow = (typeof COUNTS)[number];
export type Arrange = { perRow: number; cover: boolean; r2l: boolean; free?: boolean };

export type Layout = {
  zoom: number;
  arrange: Arrange;
  scale: number;
  sizes: Size[];
  count: number;
  width: number;
  height: number;
  rows: Rows;
  rowTop: (page: number) => number;
  rowBottom: (page: number) => number;
  top: (page: number) => number;
  left: (page: number) => number;
};

export type TileJob = {
  key: string;
  page: number;
  scaleQ: number;
  col: number;
  row: number;
  preview: boolean;
};

export type Plan = {
  jobs: TileJob[];
  show: Set<string>;
  tiles: TileJob[];
  visible: [number, number];
  near: [number, number];
};

export const DEFAULT_ARRANGE: Arrange = { perRow: 1, cover: false, r2l: false };

export function isGrid(arrange: Arrange): boolean {
  return arrange.perRow >= 4;
}

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 1;
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));
}

export function quantize(scale: number): number {
  return Math.max(1, Math.round(scale * 256));
}

export function partitionPoint(count: number, test: (index: number) => boolean): number {
  let lo = 0;
  let hi = count;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (test(mid)) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

function perRowOf(arrange: Arrange): number {
  return Math.max(1, Math.floor(arrange.perRow) || 1);
}

export function firstRow(arrange: Arrange, len: number): number {
  const n = perRowOf(arrange);
  return arrange.cover && n % 2 === 0 ? Math.min(n - 1, len) : 0;
}

export type Rows = {
  count: number;
  first: number;
  perRow: number;
  heights: Float64Array;
  above: Float64Array;
};

type Measured = { widest: number; rows: Map<string, Rows> };

const measured = new WeakMap<Size[], Measured>();

function measure(sizes: Size[]): Measured {
  const known = measured.get(sizes);
  if (known) return known;
  let widest = 0;
  for (const size of sizes) if (size.w > widest) widest = size.w;
  const made = { widest, rows: new Map<string, Rows>() };
  measured.set(sizes, made);
  return made;
}

export function rowsOf(sizes: Size[], arrange: Arrange): Rows {
  const perRow = perRowOf(arrange);
  const first = firstRow(arrange, sizes.length);
  const { rows } = measure(sizes);
  const key = `${perRow}:${first}`;
  const known = rows.get(key);
  if (known) return known;
  const count = (first > 0 ? 1 : 0) + Math.ceil((sizes.length - first) / perRow);
  const heights = new Float64Array(count);
  const above = new Float64Array(count + 1);
  const made = { count, first, perRow, heights, above };
  for (let row = 0; row < count; row++) {
    let tallest = 0;
    for (let page = rowStart(made, row); page < rowEnd(made, row, sizes.length); page++) tallest = Math.max(tallest, sizes[page].h);
    heights[row] = tallest;
    above[row + 1] = above[row] + tallest;
  }
  rows.set(key, made);
  return made;
}

function rowOfPage(rows: Rows, page: number): number {
  return page < rows.first ? 0 : (rows.first > 0 ? 1 : 0) + Math.floor((page - rows.first) / rows.perRow);
}

function rowStart(rows: Rows, row: number): number {
  if (rows.first === 0) return row * rows.perRow;
  return row === 0 ? 0 : rows.first + (row - 1) * rows.perRow;
}

function rowEnd(rows: Rows, row: number, pages: number): number {
  return Math.min(pages, rowStart(rows, row + 1));
}

export function rowSize(sizes: Size[], arrange: Arrange, page: number): Size {
  const n = perRowOf(arrange);
  const first = firstRow(arrange, sizes.length);
  const at = Math.min(Math.max(0, page), Math.max(0, sizes.length - 1));
  const start = at < first ? 0 : first + Math.floor((at - first) / n) * n;
  const end = at < first ? first : Math.min(start + n, sizes.length);
  let w = 0;
  let h = 0;
  for (let i = start; i < end; i++) {
    w = Math.max(w, sizes[i].w);
    h = Math.max(h, sizes[i].h);
  }
  return { w, h };
}

export function maxWidth(sizes: Size[]): number {
  return measure(sizes).widest;
}

export function gridZoom(maxW: number, width: number, n: number): number {
  return Math.max(0.005, (width - (n + 1) * GAP) / (n * Math.max(1, maxW)));
}

export function snapZoom(zoom: number, scale: number): number {
  const s = scale > 0 ? scale : 1;
  return quantize(zoom * s) / 256 / s;
}

export function computeLayout(sizes: Size[], zoom: number, viewport: [number, number], scale: number, arrange: Arrange = DEFAULT_ARRANGE, side = 0): Layout {
  const s = scale > 0 ? scale : 1;
  const snap = (value: number) => Math.round(value * s) / s;
  const n = perRowOf(arrange);
  const maxW = maxWidth(sizes);
  const grid = isGrid(arrange);
  const beside = Math.max(1, viewport[0] - side);
  const raw = grid && !arrange.free ? gridZoom(maxW, beside, n) : zoom;
  const z = arrange.free ? raw : snapZoom(raw, s);
  const label = grid ? LABEL : 0;
  const rows = rowsOf(sizes, arrange);
  const cell = maxW * z;
  const rowW = n * cell + (n - 1) * GAP;
  const pagesH = rows.above[rows.count] * z + rows.count * label + GAP * Math.max(0, rows.count - 1);
  const margin = (pages: number, view: number) => Math.min(GAP, Math.max(0, (pages - view) * 0.5));
  const width = side + Math.max(beside, rowW + 2 * margin(rowW, beside));
  const height = Math.max(viewport[1], pagesH + 2 * margin(pagesH, viewport[1]));
  const x0 = side + (width - side - rowW) * 0.5;
  const y0 = (height - pagesH) * 0.5;
  const topOfRow = (row: number) => snap(y0 + rows.above[row] * z + row * (label + GAP));
  const rowTop = (page: number) => topOfRow(rowOfPage(rows, page));
  const rowBottom = (page: number) => {
    const row = rowOfPage(rows, page);
    return topOfRow(row) + rows.heights[row] * z + label;
  };
  const top = (page: number) => {
    const row = rowOfPage(rows, page);
    return snap(topOfRow(row) + (rows.heights[row] - sizes[page].h) * z * 0.5);
  };
  const left = (page: number) => {
    const pw = sizes[page].w * z;
    if (n === 1) return snap(side + (width - side - pw) * 0.5);
    const row = rowOfPage(rows, page);
    const slot = page - rowStart(rows, row) + (rows.first > 0 && row === 0 ? 1 : 0);
    const col = arrange.r2l ? n - 1 - slot : slot;
    const cx = x0 + col * (cell + GAP);
    if (n === 2) return snap(col === 0 ? cx + cell - pw : cx);
    return snap(cx + (cell - pw) * 0.5);
  };
  return { zoom: z, arrange: { ...arrange, perRow: n }, scale: s, sizes, count: sizes.length, width, height, rows, rowTop, rowBottom, top, left };
}

export function pageRect(layout: Layout, page: number): Rect {
  const size = layout.sizes[page];
  return { x: layout.left(page), y: layout.top(page), w: size.w * layout.zoom, h: size.h * layout.zoom };
}

function pageOfRow(layout: Layout, row: number): number {
  return row >= layout.rows.count ? layout.count : rowStart(layout.rows, row);
}

export function range(layout: Layout, y0: number, y1: number): [number, number] {
  const { rows } = layout;
  const first = partitionPoint(rows.count, (row) => layout.rowBottom(rowStart(rows, row)) <= y0);
  const last = partitionPoint(rows.count, (row) => layout.rowTop(rowStart(rows, row)) < y1);
  return [pageOfRow(layout, first), pageOfRow(layout, Math.max(first, last))];
}

export function pageAt(layout: Layout, y: number): number {
  const { rows, count } = layout;
  if (count === 0) return 0;
  const row = Math.max(0, partitionPoint(rows.count, (at) => layout.rowTop(rowStart(rows, at)) <= y) - 1);
  const page = y < layout.rowTop(0) ? 0 : rowEnd(rows, row, count) - 1;
  if (page + 1 < count && y > (layout.rowBottom(page) + layout.rowTop(page + 1)) * 0.5) return page + 1;
  return page;
}

export function rowOf(layout: Layout, page: number): [number, number] {
  const row = rowOfPage(layout.rows, page);
  return [rowStart(layout.rows, row), rowEnd(layout.rows, row, layout.count)];
}

export function pageAtPoint(layout: Layout, point: Point): number {
  const i = pageAt(layout, point.y);
  if (layout.arrange.perRow <= 1 || layout.count === 0) return i;
  const [start, end] = rowOf(layout, i);
  let best = i;
  let bestOff = Infinity;
  for (let j = start; j < end; j++) {
    const x0 = layout.left(j);
    const x1 = x0 + layout.sizes[j].w * layout.zoom;
    const off = Math.max(x0 - point.x, point.x - x1, 0);
    if (off < bestOff) {
      bestOff = off;
      best = j;
    }
  }
  return best;
}

export function toPage(layout: Layout, point: Point): { page: number; point: Point } {
  const page = pageAtPoint(layout, point);
  return { page, point: { x: (point.x - layout.left(page)) / layout.zoom, y: (point.y - layout.top(page)) / layout.zoom } };
}

export function toView(layout: Layout, page: number, point: Point): Point {
  return { x: layout.left(page) + point.x * layout.zoom, y: layout.top(page) + point.y * layout.zoom };
}

export function fitWidthZoom(sizes: Size[], arrange: Arrange, page: number, viewportWidth: number): number {
  if (sizes.length === 0) return 1;
  const n = Math.min(perRowOf(arrange), sizes.length);
  const row = rowSize(sizes, arrange, page);
  return clampZoom((viewportWidth - (n + 1) * GAP) / (n * Math.max(1, row.w)));
}

export function fitPageZoom(sizes: Size[], arrange: Arrange, page: number, viewport: [number, number]): number {
  if (sizes.length === 0) return 1;
  const row = rowSize(sizes, arrange, page);
  const tall = (viewport[1] - 2 * GAP) / Math.max(1, row.h);
  return clampZoom(Math.min(fitWidthZoom(sizes, arrange, page, viewport[0]), tall));
}

export const AUTO_COUNTS = [1, 4, 8] as const;

export function autoPerRow(sizes: Size[], zoom: number, viewportWidth: number): PerRow {
  const cell = maxWidth(sizes) * zoom + GAP;
  const fits = cell > 0 ? Math.floor((viewportWidth - GAP) / cell) : 1;
  if (sizes.length < 4) return 1;
  let pick: PerRow = 1;
  for (const count of AUTO_COUNTS) if (count <= fits && count <= sizes.length) pick = count;
  return pick;
}

export function stepZoom(zoom: number, direction: 1 | -1): number {
  if (direction > 0) {
    for (const step of ZOOM_STEPS) if (step > zoom * 1.001) return step;
    return MAX_ZOOM;
  }
  for (let i = ZOOM_STEPS.length - 1; i >= 0; i--) if (ZOOM_STEPS[i] < zoom * 0.999) return ZOOM_STEPS[i];
  return MIN_ZOOM;
}

export function anchorScroll(before: Layout, after: Layout, scroll: Point, anchor: Point, minY = 0): Point {
  if (before.count === 0 || after.count === 0) return { x: 0, y: minY };
  const content = { x: scroll.x + anchor.x, y: scroll.y + anchor.y };
  const { page, point } = toPage(before, content);
  const target = toView(after, Math.min(page, after.count - 1), point);
  return { x: Math.max(0, target.x - anchor.x), y: Math.max(minY, target.y - anchor.y) };
}

export function scrollForPage(layout: Layout, page: number): number {
  if (layout.count === 0) return 0;
  const at = Math.min(Math.max(0, page), layout.count - 1);
  return Math.max(0, layout.rowTop(at) - GAP);
}

export function clampScroll(layout: Layout, scroll: Point, viewport: [number, number]): Point {
  return {
    x: Math.min(Math.max(0, scroll.x), Math.max(0, layout.width - viewport[0])),
    y: Math.min(Math.max(0, scroll.y), Math.max(0, layout.height - viewport[1])),
  };
}

export function previewScale(w: number, h: number): number {
  return Math.min(1.5, Math.max(0.2, 640 / Math.max(w, h, 1)));
}

export function previewKey(page: number, scaleQ: number, rev = 0): string {
  return `${page}.${rev}:${scaleQ}:p`;
}

export function tileKey(page: number, scaleQ: number, col: number, row: number, rev = 0): string {
  return `${page}.${rev}:${scaleQ}:${col}:${row}`;
}

export function previewJob(layout: Layout, page: number, rev = 0): TileJob {
  const size = layout.sizes[page];
  const scale = isGrid(layout.arrange) ? layout.zoom * layout.scale : previewScale(size.w, size.h);
  const scaleQ = quantize(scale);
  return { key: previewKey(page, scaleQ, rev), page, scaleQ, col: 0, row: 0, preview: true };
}

function intersect(a: Rect, b: Rect): Rect | null {
  const x0 = Math.max(a.x, b.x);
  const y0 = Math.max(a.y, b.y);
  const x1 = Math.min(a.x + a.w, b.x + b.w);
  const y1 = Math.min(a.y + a.h, b.y + b.h);
  return x1 > x0 && y1 > y0 ? { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } : null;
}

export function tilesIn(layout: Layout, page: number, view: Rect, rev = 0): TileJob[] {
  const rect = pageRect(layout, page);
  const hit = intersect(rect, view);
  if (!hit) return [];
  const rs = layout.zoom * layout.scale;
  const scaleQ = quantize(rs);
  const k = rs / layout.zoom;
  const fw = Math.ceil(rect.w * k);
  const fh = Math.ceil(rect.h * k);
  const c0 = Math.max(0, Math.floor(((hit.x - rect.x) * k) / TILE));
  const c1 = Math.ceil(Math.min((hit.x + hit.w - rect.x) * k, fw) / TILE);
  const r0 = Math.max(0, Math.floor(((hit.y - rect.y) * k) / TILE));
  const r1 = Math.ceil(Math.min((hit.y + hit.h - rect.y) * k, fh) / TILE);
  const out: TileJob[] = [];
  for (let row = r0; row < r1; row++) {
    for (let col = c0; col < c1; col++) out.push({ key: tileKey(page, scaleQ, col, row, rev), page, scaleQ, col, row, preview: false });
  }
  return out;
}

export function tileCenter(layout: Layout, job: TileJob): Point {
  const rect = pageRect(layout, job.page);
  const span = TILE / layout.scale;
  return { x: rect.x + (job.col + 0.5) * span, y: rect.y + (job.row + 0.5) * span };
}

export const REACH = 8;

export function planTiles(layout: Layout, scroll: Point, viewport: [number, number], revOf: (page: number) => number = () => 0, lead = 0): Plan {
  const [vw, vh] = viewport;
  const view: Rect = { x: scroll.x, y: scroll.y, w: vw, h: vh };
  const half = (TILE / layout.scale) * 0.5;
  const shown: Rect = { x: view.x - half, y: view.y - half, w: vw + 2 * half, h: vh + 2 * half };
  const visible = range(layout, view.y, view.y + vh);
  const near = range(layout, view.y - vh - Math.max(0, -lead), view.y + 2 * vh + Math.max(0, lead));
  const jobs: TileJob[] = [];
  const show = new Set<string>();
  const add = (job: TileJob) => {
    jobs.push(job);
    show.add(job.key);
  };
  for (let i = visible[0]; i < visible[1]; i++) add(previewJob(layout, i, revOf(i)));
  const grid = isGrid(layout.arrange);
  const tiles: TileJob[] = [];
  if (!grid) for (let i = visible[0]; i < visible[1]; i++) tiles.push(...tilesIn(layout, i, shown, revOf(i)));
  const cx = view.x + vw * 0.5;
  const cy = view.y + vh * 0.5;
  const distance = (job: TileJob) => {
    const c = tileCenter(layout, job);
    return (c.x - cx) ** 2 + (c.y - cy) ** 2;
  };
  tiles.sort((a, b) => distance(a) - distance(b));
  for (const tile of tiles) add(tile);
  const beside = (count: number) => {
    for (let step = 0; step < count; step++) {
      const [below, above] = [visible[1] + step, visible[0] - 1 - step];
      for (const page of lead < 0 ? [above, below] : [below, above]) {
        if (page >= near[0] && page < near[1] && !show.has(previewJob(layout, page, revOf(page)).key)) add(previewJob(layout, page, revOf(page)));
      }
    }
  };
  beside(Math.max(near[1] - visible[1], visible[0] - near[0]));
  if (!grid) {
    const ahead: Rect = { x: view.x, y: view.y - vh * 0.5, w: vw, h: vh * 2 };
    const [a0, a1] = range(layout, ahead.y, ahead.y + ahead.h);
    for (let i = a0; i < a1; i++) {
      for (const job of tilesIn(layout, i, ahead, revOf(i))) if (!show.has(job.key)) jobs.push(job);
    }
  }
  for (let step = 0; step < REACH; step++) {
    for (const page of [near[1] + step, near[0] - 1 - step]) if (page >= 0 && page < layout.count) jobs.push(previewJob(layout, page, revOf(page)));
  }
  return { jobs, show, tiles, visible, near };
}

export function tileFrame(layout: Layout, scaleQ: number, pixels: Rect): Rect {
  const perPoint = scaleQ / 256;
  const factor = layout.zoom / perPoint;
  return { x: pixels.x * factor, y: pixels.y * factor, w: pixels.w * factor, h: pixels.h * factor };
}

export function rectToView(layout: Layout, page: number, rect: Rect): Rect {
  const origin = toView(layout, page, { x: rect.x, y: rect.y });
  return { x: origin.x, y: origin.y, w: rect.w * layout.zoom, h: rect.h * layout.zoom };
}

export function revealScroll(layout: Layout, page: number, rect: Rect, scroll: Point, viewport: [number, number], side = 0): Point {
  const target = rectToView(layout, page, rect);
  const [vw, vh] = viewport;
  let y = scroll.y;
  let x = scroll.x;
  if (target.y < scroll.y + GAP || target.y + target.h > scroll.y + vh - GAP) y = target.y - vh / 3;
  if (target.x < scroll.x + side || target.x + target.w > scroll.x + vw) x = target.x + target.w / 2 - (side + vw) / 2;
  return clampScroll(layout, { x, y }, viewport);
}

export const MAX_SPAN = 95_000;

export function windowSpan(total: number, base: number): number {
  return Math.max(0, Math.min(MAX_SPAN, total - base));
}

export function windowBase(total: number, top: number, viewportHeight: number, base: number): number {
  if (total <= MAX_SPAN) return 0;
  const limit = total - MAX_SPAN;
  const room = Math.max(0, MAX_SPAN - viewportHeight);
  const margin = room / 4;
  const current = Math.min(Math.max(0, base), limit);
  const physical = top - current;
  const settled = physical >= 0 && physical <= room && (physical >= margin || current === 0) && (physical <= room - margin || current === limit);
  if (settled && current === base) return base;
  return Math.min(limit, Math.max(0, Math.round(top - room / 2)));
}
