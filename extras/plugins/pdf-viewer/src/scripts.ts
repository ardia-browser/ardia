export type Run = [text: string, shift: number];

const RAISED = pairs("0123456789+-−=()niabcdefghjklmoprstuvwxyzABDEGHIJKLMNOPRTUVWβγδθφχ/", "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁻⁼⁽⁾ⁿⁱᵃᵇᶜᵈᵉᶠᵍʰʲᵏˡᵐᵒᵖʳˢᵗᵘᵛʷˣʸᶻᴬᴮᴰᴱᴳᴴᴵᴶᴷᴸᴹᴺᴼᴾᴿᵀᵁⱽᵂᵝᵞᵟᶿᵠᵡ/");
const LOWERED = pairs("0123456789+-−=()aeoxhklmnpstijruvβγρφχ/", "₀₁₂₃₄₅₆₇₈₉₊₋₋₌₍₎ₐₑₒₓₕₖₗₘₙₚₛₜᵢⱼᵣᵤᵥᵦᵧᵨᵩᵪ/");
const PLAIN = new Map([...LOWERED, ...RAISED].map(([from, to]) => [to, from]));
const THIN = "\u2009";
const MATH_GREEK = "αβγδεζηθικλμνξοπρςστυφχψω∂ϵϑϰϕϱϖ";

function pairs(from: string, to: string): Map<string, string> {
  const shapes = [...to];
  return new Map([...from].map((char, index) => [char, shapes[index]]));
}

export function plainLetter(char: string): string {
  const code = char.codePointAt(0) ?? 0;
  if (code === 0x210e) return "h";
  if (code >= 0x1d400 && code < 0x1d6a4) {
    const at = (code - 0x1d400) % 52;
    return String.fromCharCode(at < 26 ? 65 + at : 71 + at);
  }
  if (code >= 0x1d7ce && code <= 0x1d7ff) return String((code - 0x1d7ce) % 10);
  if (code >= 0x1d6a8 && code < 0x1d7ca) {
    const at = (code - 0x1d6a8) % 58;
    return at >= 26 ? MATH_GREEK[at - 26] ?? char : char;
  }
  return PLAIN.get(char) ?? char;
}

function shifted(text: string, shift: number): string {
  const shapes = shift > 0 ? RAISED : LOWERED;
  const chars = [...text];
  const plain = chars.map((char) => (char === "φ" || plainLetter(char) === "ϕ" ? "φ" : plainLetter(char)));
  const spoken = (char: string) => /[\p{L}\p{N}]/u.test(char);
  const drawn = plain.map((char, at) => shapes.get(char) ?? (spoken(chars[at]) ? undefined : /[,;]/.test(chars[at]) && at + 1 < chars.length ? `${chars[at]}${THIN}` : chars[at]));
  if (drawn.every((char) => char !== undefined)) return drawn.join("");
  return `${shift > 0 ? "^" : "_"}${text}`;
}

export function scriptText(runs: readonly Run[]): string {
  return runs
    .map(([text, shift], index) => {
      if (!shift) return text;
      const [, lead, body, trail] = /^(\s*)(.*?)(\s*)$/su.exec(text) ?? ["", "", text, ""];
      const before = runs[index - 1]?.[0] ?? "";
      const mark = shift > 0 && !/[\p{L}\p{N})\]′]$/u.test(before) && !/^\d/.test(body);
      return body && !mark ? `${lead}${shifted(body, shift)}${trail}` : text;
    })
    .join("");
}

export function tidyMath(text: string): string {
  return text.replace(/[\ufe00-\ufe0e]/g, "").replace(/([,;])(?=[\u{1d400}-\u{1d7ff}])/gu, "$1 ").replace(/([\p{L}\d]) ,(?=[\s\d]|$)/gu, "$1,");
}
