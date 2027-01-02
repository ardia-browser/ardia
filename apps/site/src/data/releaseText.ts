const NAMED_ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " " };

function decodeReference(whole: string, reference: string) {
  if (!reference.startsWith("#")) return Object.hasOwn(NAMED_ENTITIES, reference) ? NAMED_ENTITIES[reference]! : whole;
  const hex = reference[1] === "x" || reference[1] === "X";
  const point = Number.parseInt(reference.slice(hex ? 2 : 1), hex ? 16 : 10);
  return point === 0 || point > 0x10ffff || (point >= 0xd800 && point <= 0xdfff)
    ? "\uFFFD"
    : String.fromCodePoint(point);
}

export const plainText = (html: string) =>
  html
    .replace(/<[^>]+>/g, "")
    .replace(/&(\w+|#\d+|#x[0-9a-f]+);/gi, decodeReference)
    .replace(/\s+/g, " ")
    .trim();
