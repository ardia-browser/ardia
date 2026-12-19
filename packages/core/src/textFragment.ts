
type TextFragment = { prefix?: string; start: string; end?: string; suffix?: string };

export type SelectionContext = {
  selected: string;
  before: string;
  after: string;
  pageText: string;
};

const MAX_EXACT_WORDS = 10;
const RANGE_WORDS = 3;
const MAX_CONTEXT_WORDS = 5;

const normalize = (s: string) => s.replace(/\s+/g, " ").trim();
const wordsOf = (s: string) => normalize(s).split(" ").filter(Boolean);

function hasMultipleMatches(haystack: string, needle: string): boolean {
  if (!needle) return false;
  const firstMatch = haystack.indexOf(needle);
  return firstMatch !== -1 && haystack.includes(needle, firstMatch + 1);
}

const WORD_END = /[\p{L}\p{N}_]+$/u;
const WORD_START = /^[\p{L}\p{N}_]+/u;

function toWordBoundaries({ selected, before, after, pageText }: SelectionContext): SelectionContext {
  const head = WORD_START.test(selected) ? (WORD_END.exec(before)?.[0] ?? "") : "";
  const tail = WORD_END.test(selected) ? (WORD_START.exec(after)?.[0] ?? "") : "";
  return {
    selected: head + selected + tail,
    before: before.slice(0, before.length - head.length),
    after: after.slice(tail.length),
    pageText,
  };
}

function exactFragment(
  start: string,
  beforeWords: string[],
  afterWords: string[],
  isRepeated: (text: string) => boolean,
): TextFragment {
  if (!isRepeated(start)) return { start };
  for (let n = 1; ; n++) {
    const prefix = beforeWords.slice(-n).join(" ");
    const suffix = afterWords.slice(0, n).join(" ");
    const exhausted = n >= MAX_CONTEXT_WORDS || n >= Math.max(beforeWords.length, afterWords.length);
    if (exhausted || !isRepeated([prefix, start, suffix].filter(Boolean).join(" ")))
      return { ...(prefix && { prefix }), start, ...(suffix && { suffix }) };
  }
}

function sliceEquals(a: string[], from: number, b: string[]): boolean {
  if (from < 0 || from + b.length > a.length) return false;
  for (let i = 0; i < b.length; i++) {
    if (a[from + i] !== b[i]) return false;
  }
  return true;
}

function fallbackContext(
  pageText: string,
  selBlocks: string[][],
  beforeWords: string[],
  afterWords: string[],
): { before: string[]; after: string[] } {
  const needBefore = beforeWords.length === 0;
  const needAfter = afterWords.length === 0;
  if ((!needBefore && !needAfter) || !selBlocks.length) return { before: [], after: [] };
  const pageBlocks = pageText.split(/\s*\n\s*/).map(wordsOf).filter((b) => b.length > 0);
  const span = selBlocks.length;
  if (pageBlocks.length < span) return { before: [], after: [] };
  const pageLower = pageBlocks.map((b) => b.map((w) => w.toLowerCase()));
  const selLower = selBlocks.map((b) => b.map((w) => w.toLowerCase()));
  const beforeLower = beforeWords.map((w) => w.toLowerCase());
  const afterLower = afterWords.map((w) => w.toLowerCase());
  let found: { startBlock: number; startOffset: number; endOffset: number } | null = null;
  for (let i = 0; i <= pageLower.length - span; i++) {
    if (span === 1) {
      const line = pageLower[i]!;
      const needle = selLower[0]!;
      for (let pos = 0; pos + needle.length <= line.length; pos++) {
        if (!sliceEquals(line, pos, needle)) continue;
        if (!needBefore && !sliceEquals(line, pos - beforeLower.length, beforeLower)) continue;
        if (!needAfter && !sliceEquals(line, pos + needle.length, afterLower)) continue;
        if (found) return { before: [], after: [] };
        found = { startBlock: i, startOffset: pos, endOffset: pos + needle.length };
      }
    } else {
      const firstLine = pageLower[i]!;
      const firstSel = selLower[0]!;
      const lastLine = pageLower[i + span - 1]!;
      const lastSel = selLower[span - 1]!;
      const startOffset = firstLine.length - firstSel.length;
      if (!sliceEquals(firstLine, startOffset, firstSel)) continue;
      if (!needBefore && !sliceEquals(firstLine, startOffset - beforeLower.length, beforeLower)) continue;
      let middleOk = true;
      for (let k = 1; k < span - 1; k++) {
        if (pageLower[i + k]!.length !== selLower[k]!.length || !sliceEquals(pageLower[i + k]!, 0, selLower[k]!)) {
          middleOk = false;
          break;
        }
      }
      if (!middleOk) continue;
      if (!sliceEquals(lastLine, 0, lastSel)) continue;
      if (!needAfter && !sliceEquals(lastLine, lastSel.length, afterLower)) continue;
      if (found) return { before: [], after: [] };
      found = { startBlock: i, startOffset, endOffset: lastSel.length };
    }
  }
  if (!found) return { before: [], after: [] };
  const endBlock = found.startBlock + span - 1;
  const before = needBefore
    ? found.startOffset > 0
      ? pageBlocks[found.startBlock]!.slice(0, found.startOffset)
      : found.startBlock > 0
        ? pageBlocks[found.startBlock - 1]!
        : []
    : [];
  const after = needAfter
    ? found.endOffset < pageBlocks[endBlock]!.length
      ? pageBlocks[endBlock]!.slice(found.endOffset)
      : endBlock + 1 < pageBlocks.length
        ? pageBlocks[endBlock + 1]!
        : []
    : [];
  return { before, after };
}

export function chooseTextFragment(context: SelectionContext): TextFragment | null {
  const { selected, before, after, pageText } = toWordBoundaries(context);
  const blocks = selected.split(/\s*\n\s*/).map(normalize).filter(Boolean);
  if (!blocks.length) return null;
  const page = normalize(pageText).toLowerCase();
  const isRepeated = (text: string) => hasMultipleMatches(page, text.toLowerCase());
  const selBlocks = blocks.map(wordsOf);
  const all = selBlocks.flat();
  let beforeWords = wordsOf(before);
  let afterWords = wordsOf(after);
  if (!beforeWords.length || !afterWords.length) {
    const extra = fallbackContext(pageText, selBlocks, beforeWords, afterWords);
    if (!beforeWords.length) beforeWords = extra.before;
    if (!afterWords.length) afterWords = extra.after;
  }

  if (blocks.length === 1 && all.length <= MAX_EXACT_WORDS) {
    return exactFragment(all.join(" "), beforeWords, afterWords, isRepeated);
  }
  const first = selBlocks[0]!;
  const last = selBlocks[selBlocks.length - 1]!;
  const singleBlock = selBlocks.length === 1;
  const startLimit = singleBlock ? Math.max(1, all.length - 1) : first.length;
  let startN = Math.min(RANGE_WORDS, startLimit);
  while (startN < startLimit && isRepeated(first.slice(0, startN).join(" "))) startN++;
  const start = first.slice(0, startN).join(" ");
  let prefix: string | undefined;
  if (isRepeated(start) && beforeWords.length) {
    const maxP = Math.min(MAX_CONTEXT_WORDS, beforeWords.length);
    for (let p = 1; p <= maxP; p++) {
      const candidate = beforeWords.slice(-p).join(" ");
      if (p === maxP || !isRepeated(`${candidate} ${start}`)) {
        prefix = candidate || undefined;
        break;
      }
    }
  }
  const restLower = all.slice(startN).join(" ").toLowerCase();
  const endLimit = singleBlock ? Math.max(1, all.length - startN) : last.length;
  const matchesOnlyAtEnd = (endStr: string, suffixStr: string) => {
    const endLower = endStr.toLowerCase();
    const suffixLower = suffixStr.toLowerCase();
    const haystack = suffixLower ? `${restLower} ${suffixLower}` : restLower;
    const needle = suffixLower ? `${endLower} ${suffixLower}` : endLower;
    return haystack.length >= needle.length && haystack.indexOf(needle) === haystack.length - needle.length;
  };
  let endN = Math.min(RANGE_WORDS, endLimit);
  while (endN < endLimit && !matchesOnlyAtEnd(last.slice(-endN).join(" "), "")) endN++;
  const end = last.slice(-endN).join(" ");
  let suffix: string | undefined;
  if (!matchesOnlyAtEnd(end, "") && afterWords.length) {
    const maxS = Math.min(MAX_CONTEXT_WORDS, afterWords.length);
    for (let s = 1; s <= maxS; s++) {
      const candidate = afterWords.slice(0, s).join(" ");
      if (s === maxS || matchesOnlyAtEnd(end, candidate)) {
        suffix = candidate || undefined;
        break;
      }
    }
  }
  if (singleBlock && !matchesOnlyAtEnd(end, suffix ?? "")) {
    return exactFragment(all.join(" "), beforeWords, afterWords, isRepeated);
  }
  return { ...(prefix && { prefix }), start, ...(end && { end }), ...(suffix && { suffix }) };
}

const encodeTerm = (s: string) => encodeURIComponent(s).replace(/-/g, "%2D");

function textDirective({ prefix, start, end, suffix }: TextFragment): string {
  const parts = [prefix && `${encodeTerm(prefix)}-`, encodeTerm(start), end && encodeTerm(end), suffix && `-${encodeTerm(suffix)}`];
  return `text=${parts.filter(Boolean).join(",")}`;
}

export function withTextFragment(url: string, fragment: TextFragment): string {
  const hash = url.indexOf("#");
  const base = hash === -1 ? url : url.slice(0, hash);
  let ref = hash === -1 ? "" : url.slice(hash + 1);
  const directive = ref.indexOf(":~:");
  if (directive !== -1) ref = ref.slice(0, directive);
  return `${base}#${ref}:~:${textDirective(fragment)}`;
}
