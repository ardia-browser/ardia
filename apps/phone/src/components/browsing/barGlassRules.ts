import { readableInkOn, withAlpha } from "../../lib/color.ts";
import type { BarTint, InterfaceStyleChoice } from "../../lib/appearance.ts";
import type { Design } from "../../lib/design.ts";

export const barUsesSystemGlass = (native: boolean, design: Design, choice: InterfaceStyleChoice) => native && design === "redesigned" && choice === "glass";

export const PLUS_GLASS_TINT_SHARE = 0.15;
export const DARK_BAR_GLASS = "#2C2C2E";
export const PLUS_GLYPH_CONTRAST = 3;

export type PlusTint = { glass: string | null; glyph: string | null };

export function plusTint(enabled: boolean, neutral: boolean, color: string, dark: boolean): PlusTint {
  if (!enabled || neutral) return { glass: null, glyph: null };
  if (dark) return { glass: null, glyph: readableInkOn(DARK_BAR_GLASS, color, PLUS_GLYPH_CONTRAST) };
  return { glass: withAlpha(color, PLUS_GLASS_TINT_SHARE), glyph: null };
}

export const UNTINTED: PlusTint = { glass: null, glyph: null };

export type BarTintPart = "plus" | "side";

export const barTintCovers = (choice: BarTint, part: BarTintPart) => choice === "bar" || (choice === "plus" && part === "plus");

export function barTintFor(choice: BarTint, part: BarTintPart, neutral: boolean, color: string, dark: boolean, systemGlass: boolean): PlusTint {
  if (!barTintCovers(choice, part)) return UNTINTED;
  const tint = plusTint(true, neutral, color, dark);
  return systemGlass ? tint : { glass: tint.glass, glyph: null };
}

export const inkOnGlass = (incognito: boolean, glassDark: boolean | null, themeDark: boolean) => incognito || (glassDark ?? themeDark);
