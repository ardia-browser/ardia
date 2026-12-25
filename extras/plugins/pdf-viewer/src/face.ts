import { ADVANCES, ALPHABET, BLEND, BLEND_FROM, CHARS, LEFT, PAIRS, PAIR_VALUES, RIGHT, TRACK, TRACK_FROM, UNITS } from "./face-table.ts";

export type Weight = keyof typeof ADVANCES;

const WIDE = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe4f\uff00-\uff60]/;
const OTHER = 0.6;

const places = new Map([...CHARS].map((char, at) => [char, at]));
const values = new Map([...ALPHABET].map((char, at) => [char, at]));
const kindsOf = (text: string) => [...text].map((char) => values.get(char) ?? 0);
const left = kindsOf(LEFT);
const right = kindsOf(RIGHT);
const kernsOf = (rows: readonly string[]) => rows.map((row) => kindsOf(row).map((value) => PAIR_VALUES[value]));
const kernSmall = kernsOf(PAIRS.small);
const kernLarge = kernsOf(PAIRS.large);

function along(table: readonly number[], at: number): number {
  const place = Math.min(table.length - 1, Math.max(0, at));
  const low = Math.floor(place);
  const high = Math.min(table.length - 1, low + 1);
  return table[low] + (table[high] - table[low]) * (place - low);
}

const TAB = 4;

export function hasLetter(char: string): boolean {
  return places.has(char) || char === "\t" || char === "\u00a0";
}

export function offsetsOf(text: string, size: number, weight: Weight): Float64Array {
  const { small, large } = ADVANCES[weight];
  const blend = along(BLEND, (size - BLEND_FROM) * 2);
  const track = along(TRACK, size - TRACK_FROM);
  const unit = size / UNITS;
  const offsets = new Float64Array(text.length + 1);
  let x = 0;
  let before = -1;
  for (let at = 0; at < text.length; ) {
    const char = String.fromCodePoint(text.codePointAt(at) ?? 32);
    const place = places.get(char === "\u00a0" ? " " : char);
    if (char === "\t") {
      const space = places.get(" ") ?? 0;
      x += TAB * (small[space] + (large[space] - small[space]) * blend + track) * unit;
      before = -1;
    } else if (place === undefined) {
      x += size * (WIDE.test(char) || char.length > 1 ? 1 : OTHER);
      before = -1;
    } else {
      const near = before < 0 ? 0 : kernSmall[left[before]][right[place]];
      const far = before < 0 ? 0 : kernLarge[left[before]][right[place]];
      x += (small[place] + near + (large[place] + far - small[place] - near) * blend + track) * unit;
      before = place;
    }
    for (let k = 1; k < char.length; k++) offsets[at + k] = offsets[at];
    at += char.length;
    offsets[at] = x;
  }
  return offsets;
}
