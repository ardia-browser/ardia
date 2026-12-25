export type LayoutTab = "numbers" | "watermark" | "crop" | "rotate";
export type PageNumberPosition = "top-left" | "top-center" | "top-right" | "bottom-left" | "bottom-center" | "bottom-right";
export type PageScope = "all" | "current" | "odd" | "even" | "range";
export type WatermarkMode = "text" | "image";
export type WatermarkPosition = "center" | "tile" | "top-left" | "top-right" | "bottom-left" | "bottom-right";
export type CropUnit = "pt" | "percent";

export type PageNumberRequest = {
  position: PageNumberPosition;
  format: string;
  startNumber: number;
  fontSize: number;
  marginPt: number;
  color: string;
  pages?: number[];
};

export type WatermarkRequest = {
  text?: string;
  imagePath?: string;
  opacity: number;
  rotation: number;
  fontSize: number;
  color: string;
  position: WatermarkPosition;
  behind: boolean;
  pages?: number[];
};

export type CropRequest = {
  top: number;
  right: number;
  bottom: number;
  left: number;
  unit: CropUnit;
  pages?: number[];
};

export type RotateRequest = {
  pages: number[];
  degrees: number;
};

export type LayoutModalState = {
  tab: LayoutTab;
  numberPosition: PageNumberPosition;
  numberFormat: string;
  numberStart: string;
  numberFontSize: number;
  numberMarginPt: number;
  numberColor: string;
  numberScope: "all" | "current" | "range";
  numberRange: string;
  watermarkMode: WatermarkMode;
  watermarkText: string;
  watermarkImagePath: string;
  watermarkOpacity: number;
  watermarkRotation: number;
  watermarkFontSize: number;
  watermarkColor: string;
  watermarkPosition: WatermarkPosition;
  watermarkBehind: boolean;
  watermarkScope: "all" | "current";
  cropTop: string;
  cropRight: string;
  cropBottom: string;
  cropLeft: string;
  cropUnit: CropUnit;
  cropScope: "all" | "current";
  rotateScope: PageScope;
  rotateRange: string;
  rotateDegrees: number;
};

export function initialLayoutModalState(tab: LayoutTab = "numbers"): LayoutModalState {
  return {
    tab,
    numberPosition: "bottom-center",
    numberFormat: "{n} / {pages}",
    numberStart: "1",
    numberFontSize: 10.5,
    numberMarginPt: 28,
    numberColor: "#3a3a44",
    numberScope: "all",
    numberRange: "",
    watermarkMode: "text",
    watermarkText: "CONFIDENTIAL",
    watermarkImagePath: "",
    watermarkOpacity: 0.3,
    watermarkRotation: -45,
    watermarkFontSize: 54,
    watermarkColor: "#6e6e78",
    watermarkPosition: "center",
    watermarkBehind: false,
    watermarkScope: "all",
    cropTop: "36",
    cropRight: "36",
    cropBottom: "36",
    cropLeft: "36",
    cropUnit: "pt",
    cropScope: "all",
    rotateScope: "current",
    rotateRange: "",
    rotateDegrees: 90,
  };
}

export function parsePageRangeInput(input: string, pageCount: number): number[] {
  if (pageCount <= 0) return [];
  const out = new Set<number>();
  for (const raw of input.split(",")) {
    const part = raw.trim();
    if (!part) continue;
    const dash = part.indexOf("-");
    if (dash >= 0) {
      const a = Number.parseInt(part.slice(0, dash).trim(), 10);
      const b = Number.parseInt(part.slice(dash + 1).trim(), 10);
      if (!Number.isFinite(a) || !Number.isFinite(b)) continue;
      const start = Math.max(1, Math.min(a, b));
      const end = Math.min(pageCount, Math.max(a, b));
      for (let p = start; p <= end; p++) out.add(p - 1);
    } else {
      const single = Number.parseInt(part, 10);
      if (Number.isFinite(single) && single >= 1 && single <= pageCount) out.add(single - 1);
    }
  }
  return [...out].sort((a, b) => a - b);
}

export function rotateTargetPages(scope: PageScope, currentPage: number, pageCount: number, customRange = ""): number[] {
  if (pageCount <= 0) return [];
  const safeCurrent = Math.max(0, Math.min(pageCount - 1, currentPage));
  if (scope === "current") return [safeCurrent];
  if (scope === "all") return Array.from({ length: pageCount }, (_, i) => i);
  if (scope === "odd") return Array.from({ length: pageCount }, (_, i) => i).filter((i) => i % 2 === 0);
  if (scope === "even") return Array.from({ length: pageCount }, (_, i) => i).filter((i) => i % 2 === 1);
  return parsePageRangeInput(customRange, pageCount);
}

export function formatPageNumberPreview(format: string, startNumber: number, pageIndex: number, pageCount: number): string {
  const start = Number.isFinite(startNumber) ? Math.max(1, Math.floor(startNumber)) : 1;
  const total = Math.max(1, Math.floor(pageCount));
  const safeIndex = Math.max(0, Math.floor(pageIndex));
  const n = start + safeIndex;
  const trimmed = format.trim();
  const template =
    trimmed === "" || trimmed === "1"
      ? "{n}"
      : trimmed === "1 / N" || trimmed === "1/N"
        ? "{n} / {pages}"
        : trimmed === "Page 1 of N"
          ? "Page {n} of {pages}"
          : trimmed.replaceAll("{total}", "{pages}");
  return template.replaceAll("{n}", String(n)).replaceAll("{pages}", String(total)).replaceAll("{page}", String(safeIndex + 1));
}

export function computeCropPreview(
  size: { w: number; h: number },
  margins: { top: number; right: number; bottom: number; left: number },
  unit: CropUnit,
): { x0: number; y0: number; x1: number; y1: number; width: number; height: number; clamped: boolean } {
  const pw = Math.max(1, Number.isFinite(size.w) ? size.w : 612);
  const ph = Math.max(1, Number.isFinite(size.h) ? size.h : 792);
  const clean = (value: number) => (Number.isFinite(value) && value > 0 ? value : 0);
  let left = unit === "percent" ? (pw * clean(margins.left)) / 100 : clean(margins.left);
  let right = unit === "percent" ? (pw * clean(margins.right)) / 100 : clean(margins.right);
  let top = unit === "percent" ? (ph * clean(margins.top)) / 100 : clean(margins.top);
  let bottom = unit === "percent" ? (ph * clean(margins.bottom)) / 100 : clean(margins.bottom);
  const minW = Math.max(1, Math.min(36, pw));
  const minH = Math.max(1, Math.min(36, ph));
  let clamped = false;
  const maxX = Math.max(0, pw - minW);
  if (left + right > maxX && left + right > 0) {
    const k = maxX / (left + right);
    left *= k;
    right *= k;
    clamped = true;
  }
  const maxY = Math.max(0, ph - minH);
  if (top + bottom > maxY && top + bottom > 0) {
    const k = maxY / (top + bottom);
    top *= k;
    bottom *= k;
    clamped = true;
  }
  const round2 = (value: number) => Math.round(value * 100) / 100;
  const x0 = round2(left);
  const y0 = round2(top);
  const x1 = round2(pw - right);
  const y1 = round2(ph - bottom);
  return { x0, y0, x1, y1, width: round2(x1 - x0), height: round2(y1 - y0), clamped };
}

export function parseNonNegative(raw: string, fallback = 0): number {
  const value = Number.parseFloat(raw);
  return Number.isFinite(value) && value >= 0 ? value : fallback;
}

export function buildPageNumberRequest(state: LayoutModalState, currentPage: number, pageCount: number): PageNumberRequest {
  const startNumber = Math.max(1, Number.parseInt(state.numberStart, 10) || 1);
  const pages =
    state.numberScope === "all"
      ? undefined
      : state.numberScope === "current"
        ? [Math.max(0, Math.min(pageCount - 1, currentPage))]
        : parsePageRangeInput(state.numberRange, pageCount);
  return {
    position: state.numberPosition,
    format: state.numberFormat.trim() || "{n}",
    startNumber,
    fontSize: state.numberFontSize,
    marginPt: state.numberMarginPt,
    color: state.numberColor,
    ...(pages ? { pages } : {}),
  };
}

export function buildWatermarkRequest(state: LayoutModalState, currentPage: number, pageCount: number): WatermarkRequest | null {
  const pages = state.watermarkScope === "current" ? [Math.max(0, Math.min(pageCount - 1, currentPage))] : undefined;
  if (state.watermarkMode === "image") {
    const imagePath = state.watermarkImagePath.trim();
    if (!imagePath) return null;
    return {
      imagePath,
      opacity: state.watermarkOpacity,
      rotation: state.watermarkRotation,
      fontSize: state.watermarkFontSize,
      color: state.watermarkColor,
      position: state.watermarkPosition,
      behind: state.watermarkBehind,
      ...(pages ? { pages } : {}),
    };
  }
  const text = state.watermarkText.replace(/\s*\n\s*/g, " ").trim();
  if (!text) return null;
  return {
    text,
    opacity: state.watermarkOpacity,
    rotation: state.watermarkRotation,
    fontSize: state.watermarkFontSize,
    color: state.watermarkColor,
    position: state.watermarkPosition,
    behind: state.watermarkBehind,
    ...(pages ? { pages } : {}),
  };
}

export function buildCropRequest(state: LayoutModalState, currentPage: number, pageCount: number): CropRequest {
  const pages = state.cropScope === "current" ? [Math.max(0, Math.min(pageCount - 1, currentPage))] : undefined;
  return {
    top: parseNonNegative(state.cropTop, 0),
    right: parseNonNegative(state.cropRight, 0),
    bottom: parseNonNegative(state.cropBottom, 0),
    left: parseNonNegative(state.cropLeft, 0),
    unit: state.cropUnit,
    ...(pages ? { pages } : {}),
  };
}

export function buildRotateRequest(state: LayoutModalState, currentPage: number, pageCount: number): RotateRequest | null {
  const pages = rotateTargetPages(state.rotateScope, currentPage, pageCount, state.rotateRange);
  if (!pages.length) return null;
  return { pages, degrees: state.rotateDegrees };
}
