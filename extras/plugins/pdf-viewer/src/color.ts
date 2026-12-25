import type { Point } from "./layout.ts";

export type Hsv = { h: number; s: number; v: number };

const part = (value: number): string => Math.max(0, Math.min(255, Math.round(value * 255))).toString(16).padStart(2, "0");

export function hexOf({ h, s, v }: Hsv): string {
  const channel = (n: number): number => {
    const k = (n + (((h % 360) + 360) % 360) / 60) % 6;
    return v - v * s * Math.max(0, Math.min(k, 4 - k, 1));
  };
  return `#${part(channel(5))}${part(channel(3))}${part(channel(1))}`;
}

export function parseHex(text: string): string | null {
  const found = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(text.trim());
  if (!found) return null;
  const digits = found[1].toLowerCase();
  return `#${digits.length === 3 ? [...digits].map((digit) => digit + digit).join("") : digits}`;
}

export function hsvOf(hex: string): Hsv {
  const [r, g, b] = [1, 3, 5].map((at) => (Number.parseInt(hex.slice(at, at + 2), 16) || 0) / 255);
  const v = Math.max(r, g, b);
  const reach = v - Math.min(r, g, b);
  if (!reach) return { h: 0, s: 0, v };
  const turn = v === r ? (g - b) / reach : v === g ? (b - r) / reach + 2 : (r - g) / reach + 4;
  return { h: (turn * 60 + 360) % 360, s: reach / v, v };
}

export function keptHsv(hex: string, last: Hsv | null): Hsv {
  return last && hexOf(last) === hex ? last : hsvOf(hex);
}

export function wheelPick(point: Point, size: number, v: number): Hsv {
  const [x, y] = [point.x - size / 2, point.y - size / 2];
  return { h: ((Math.atan2(y, x) * 180) / Math.PI + 360) % 360, s: Math.min(1, Math.hypot(x, y) / (size / 2)), v: v < 0.25 ? 1 : v };
}

export function wheelSpot({ h, s }: Hsv, size: number): Point {
  const angle = (h * Math.PI) / 180;
  return { x: size / 2 + (Math.cos(angle) * s * size) / 2, y: size / 2 + (Math.sin(angle) * s * size) / 2 };
}
