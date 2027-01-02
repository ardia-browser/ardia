type Rgb = [number, number, number];
export type ProfileLook = { stops: Array<{ color: { r: number; g: number; b: number; a?: number } }>; intensity: number; translucency: number; grain: number; texture: string; angle?: number };
export type Backdrop = { columns: number; colors: string[]; grain: number };

const COLUMNS = 16;
const ROWS = 10;
const ASPECT = 1.6;
const REACH = 0.75;
const BLUR = { dark: 36 / 255, light: 1 };
const STRENGTH: Record<string, number> = { grain: 0.8, sand: 0.15, denim: 0.6, tweed: 0.4 };
const clamp = (value: number): number => Math.max(0, Math.min(1, value));
const decode = (c: number): number => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const encode = (c: number): number => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);
const mix = (a: Rgb, b: Rgb, t: number): Rgb => [0, 1, 2].map((at) => a[at] + (b[at] - a[at]) * t) as Rgb;

export function hex(color: Rgb): string {
  return `#${color.map((c) => Math.round(clamp(c) * 255).toString(16).padStart(2, "0")).join("")}`;
}

function oklab(color: Rgb): Rgb {
  const [r, g, b] = color.map((c) => decode(clamp(c)));
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s];
}

function rgb([L, a, b]: Rgb): Rgb {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s].map(
    (c) => encode(Math.max(0, c)),
  ) as Rgb;
}

function along(degrees: number, x: number, y: number, corner: boolean): number {
  const turn = (degrees * Math.PI) / 180;
  const [dx, dy] = [Math.sin(turn), -Math.cos(turn)];
  const half = corner ? (ASPECT * Math.abs(dx) + Math.abs(dy)) / 2 : (Math.hypot(ASPECT * dx, dy) * Math.hypot(ASPECT, 1)) / (2 * ASPECT);
  return ((x - 0.5) * ASPECT * dx + (y - 0.5) * dy) / (2 * half) + 0.5;
}

function gradient(look: ProfileLook, x: number, y: number): Rgb {
  const angle = look.angle ?? 135;
  const [first, second = first, third] = look.stops.map(({ color }) => [color.r, color.g, color.b] as Rgb);
  const base = rgb(mix(oklab(first), oklab(second), clamp(along(angle, x, y, false) / REACH)));
  return third ? mix(base, third, clamp(along(angle + 45, x, y, true)) * (look.stops[2].color.a ?? 1)) : base;
}

export function profileLook(value: any): ProfileLook | null {
  const number = (one: unknown, fallback: number) => (typeof one === "number" && Number.isFinite(one) ? clamp(one) : fallback);
  const stops = (Array.isArray(value?.stops) ? value.stops : []).filter((stop: any) => ["r", "g", "b"].every((key) => Number.isFinite(stop?.color?.[key]))).slice(0, 3);
  if (!stops.length) return null;
  const angle = Number.isFinite(value.angle) ? value.angle : undefined;
  return { stops, intensity: number(value.intensity, 0.6), translucency: number(value.translucency, 1), grain: number(value.grain, 0), texture: String(value.texture ?? "grain"), angle };
}

export function backdropOf(look: ProfileLook, dark: boolean, fill: { color: Rgb; alpha: number }): Backdrop {
  const strength = 0.2 + 0.55 * look.intensity;
  const layer = 1 - look.translucency * (1 - strength);
  const under = look.translucency * Math.min(strength, 0.5) * (dark ? 0.35 : 1);
  const grey = dark ? BLUR.dark * (1 - under) : 1;
  const colors = Array.from({ length: COLUMNS * ROWS }, (_, at) => {
    const window = mix([grey, grey, grey], gradient(look, (at % COLUMNS) / (COLUMNS - 1), Math.floor(at / COLUMNS) / (ROWS - 1)).map(clamp) as Rgb, layer);
    return hex(mix(window, fill.color, fill.alpha));
  });
  return { columns: COLUMNS, colors, grain: look.grain * (STRENGTH[look.texture] ?? STRENGTH.grain) * (1 - fill.alpha) };
}

export function middle({ columns, colors }: Backdrop): string {
  return colors[Math.floor(colors.length / columns / 2) * columns + columns / 2];
}
