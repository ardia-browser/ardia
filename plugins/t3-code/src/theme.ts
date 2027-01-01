import { backdropOf, middle } from "./backdrop.ts";
import type { Backdrop, ProfileLook } from "./backdrop.ts";

export type Theme = { dark: boolean; tokens: Record<string, string>; glass?: boolean; backdrop?: Backdrop };

const HEX = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})?$/i;

function channels(color: string): number[] | null {
  const match = HEX.exec(color);
  return match && [match[1], match[2], match[3], match[4] ?? "ff"].map((part) => parseInt(part, 16));
}

export function over(color: string, base: string): string {
  const top = channels(color);
  const under = channels(base);
  if (!top || !under) return color;
  const alpha = top[3] / 255;
  return `#${[0, 1, 2].map((at) => Math.round(top[at] * alpha + under[at] * (1 - alpha)).toString(16).padStart(2, "0")).join("")}`;
}

const TINTS: Record<string, string> = {
  plum: "#b25b6b",
  blue: "#5b8fb2",
  purple: "#605bb2",
  pink: "#b25b6b",
  red: "#b25b5f",
  orange: "#b2745b",
  yellow: "#b2965b",
  green: "#5bb294",
};

export function pageColor(theme: Theme, space: string): string {
  const card = theme.tokens.background ?? "";
  if (theme.tokens.page) return over(theme.tokens.page, card);
  const base = theme.dark ? "#161616" : "#ffffff";
  const tint = TINTS[space];
  const window = tint ? over(`${over("#ffffff24", tint)}${theme.dark ? "2e" : "45"}`, base) : base;
  return over(/^#[0-9a-f]{6}$/i.test(card) ? `${card}${theme.dark ? "80" : "b3"}` : card, window);
}

function presetLook(tint: string, dark: boolean): ProfileLook {
  const [r, g, b] = channels(tint)!.map((value) => value / 255);
  const lift = (value: number) => value + (1 - value) * 0.35;
  const strength = dark ? 0.18 : 0.27;
  return { stops: [{ color: { r, g, b } }, { color: { r: lift(r), g: lift(g), b: lift(b) } }], intensity: Math.max(0, (strength - 0.2) / 0.55), translucency: 1, grain: 0, texture: "grain", angle: 180 };
}

export function pageBackdrop(theme: Theme, space: string, look: ProfileLook | null): Backdrop | undefined {
  const shown = look ?? (TINTS[space] ? presetLook(TINTS[space], theme.dark) : null);
  const card = channels(theme.tokens.background ?? "");
  if (!shown || !card || theme.tokens.page) return undefined;
  const alpha = card[3] === 255 ? (theme.dark ? 0.5 : 0.7) : card[3] / 255;
  return backdropOf(shown, theme.dark, { color: [card[0] / 255, card[1] / 255, card[2] / 255], alpha });
}

export function opaque(theme: Theme, space: string, look: ProfileLook | null = null): Theme {
  const backdrop = pageBackdrop(theme, space, look);
  const page = backdrop ? middle(backdrop) : pageColor(theme, space);
  const tokens = Object.fromEntries(Object.entries(theme.tokens).map(([name, color]) => [name, over(color, page)]));
  return { dark: theme.dark, tokens: { ...tokens, background: page }, ...(backdrop ? { backdrop } : {}) };
}
