export type Glyph = { width: number; outline: readonly number[] };

const WIDTHS = [
  278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278,
  500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500,
  278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const GUESS = 556;

export const FIRST_LETTERS = Array.from({ length: 0x17f - 0x20 }, (_, at) => String.fromCodePoint(0x20 + at)).filter((char) => !/[\u007f-\u009f\u00ad]/.test(char)).join("") + "–—‘’“”•…€™";

const known = new Map<string, Glyph | null>();

export function advanceOf(char: string): number {
  return known.get(char)?.width ?? WIDTHS[(char.codePointAt(0) ?? 0) - 32] ?? GUESS;
}

export function glyphOf(char: string): Glyph | null {
  return known.get(char) ?? null;
}

export function strangers(text: string): string {
  return [...new Set(text.replaceAll("\n", ""))].filter((char) => !known.has(char)).join("");
}

export function undrawable(text: string): string {
  return [...new Set(text)].filter((char) => known.get(char) === null).join("");
}

export function learnGlyphs(asked: string, reply: unknown): void {
  const list = (reply as { glyphs?: Record<string, unknown> } | null)?.glyphs ?? {};
  for (const char of asked) {
    const [width, outline] = Array.isArray(list[char]) ? (list[char] as unknown[]) : [];
    known.set(char, typeof width === "number" && Array.isArray(outline) ? { width, outline: outline as number[] } : null);
  }
}

export function forgetGlyphs(): void {
  known.clear();
}
