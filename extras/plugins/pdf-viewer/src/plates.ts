import { computeCropPreview, parseNonNegative } from "./layout-ops.ts";
import type { LayoutModalState } from "./layout-ops.ts";
import type { Size } from "./layout.ts";

export type PlateCommand = Record<string, unknown>;
export type Plate = { w: number; h: number; zoom: number };

export const PLATE_ROOM = { w: 132, h: 176 };
const LINE = "#0000001a";
const LINES = [0.62, 0.82, 0.78, 0.84, 0.46, 0, 0.8, 0.84, 0.74, 0.82, 0.58];

export function fitPlate(size: Size): Plate {
  const w = Math.max(1, size.w);
  const h = Math.max(1, size.h);
  const zoom = Math.min(PLATE_ROOM.w / w, PLATE_ROOM.h / h);
  return { w: Math.round(w * zoom), h: Math.round(h * zoom), zoom };
}

export function textLines(plate: Plate, degrees = 0): PlateCommand[] {
  const turned = Math.abs(degrees % 180) === 90;
  const w = turned ? plate.h : plate.w;
  const h = turned ? plate.w : plate.h;
  const left = w * 0.09;
  const step = (h * 0.72) / LINES.length;
  const turn = (x: number, y: number): [number, number] => {
    if (degrees === 90) return [plate.w - y, x];
    if (degrees === -90) return [y, plate.h - x];
    if (Math.abs(degrees) === 180) return [plate.w - x, plate.h - y];
    return [x, y];
  };
  return LINES.flatMap((length, index) => {
    if (!length) return [];
    const y = h * 0.16 + index * step;
    const [x1, y1] = turn(left, y);
    const [x2, y2] = turn(left + (w - 2 * left) * length, y);
    return [{ type: "line", x1, y1, x2, y2, stroke: index === 0 ? "#00000040" : LINE, width: index === 0 ? 3.5 : 2 }];
  });
}

export function cropCommands(state: LayoutModalState, size: Size): PlateCommand[] {
  const plate = fitPlate(size);
  const margins = { top: parseNonNegative(state.cropTop), right: parseNonNegative(state.cropRight), bottom: parseNonNegative(state.cropBottom), left: parseNonNegative(state.cropLeft) };
  const kept = computeCropPreview(size, margins, state.cropUnit);
  const x = kept.x0 * plate.zoom;
  const y = kept.y0 * plate.zoom;
  const w = kept.width * plate.zoom;
  const h = kept.height * plate.zoom;
  const shade = "#0000002e";
  return [
    ...textLines(plate),
    { type: "rect", x: 0, y: 0, w: plate.w, h: y, fill: shade },
    { type: "rect", x: 0, y: y + h, w: plate.w, h: Math.max(0, plate.h - y - h), fill: shade },
    { type: "rect", x: 0, y, w: x, h, fill: shade },
    { type: "rect", x: x + w, y, w: Math.max(0, plate.w - x - w), h, fill: shade },
    { type: "rect", x, y, w, h, stroke: "accent", width: 1.5 },
  ];
}
