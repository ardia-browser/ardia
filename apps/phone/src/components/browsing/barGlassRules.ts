import { withAlpha } from "../../lib/color.ts";
import { spaceWash } from "../../lib/menuTint.ts";
import type { BarTint, InterfaceStyleChoice } from "../../lib/appearance.ts";
import type { Design } from "../../lib/design.ts";

export const barUsesSystemGlass = (native: boolean, design: Design, choice: InterfaceStyleChoice) => native && design === "redesigned" && choice === "glass";

export const PLUS_GLASS_TINT_SHARE = 0.15;

export type PlusTint = { glass: string | null };

export const UNTINTED: PlusTint = { glass: null };

export function plusTint(enabled: boolean, neutral: boolean, color: string, dark: boolean): PlusTint {
  if (!enabled || neutral) return UNTINTED;
  return { glass: dark ? spaceWash(color, true) : withAlpha(color, PLUS_GLASS_TINT_SHARE) };
}

export type BarTintPart = "plus" | "side";

export const barTintCovers = (choice: BarTint, part: BarTintPart) => choice === "bar" || (choice === "plus" && part === "plus");

export const barTintFor = (choice: BarTint, part: BarTintPart, neutral: boolean, color: string, dark: boolean): PlusTint => (barTintCovers(choice, part) ? plusTint(true, neutral, color, dark) : UNTINTED);

export const inkOnGlass = (incognito: boolean, glassDark: boolean | null, themeDark: boolean) => incognito || (glassDark ?? themeDark);
