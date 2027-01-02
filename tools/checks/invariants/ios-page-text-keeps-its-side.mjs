import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const DIRECTION_FILE = "apps/ios/ArdiaUI/Sources/ArdiaDesign/Components/ReadingDirection.swift";
const VIEW_FILES = [
  "apps/ios/ArdiaUI/Sources/ArdiaBrowsing/Reader/ReaderView.swift",
  "apps/ios/ArdiaUI/Sources/ArdiaWeb/Overlays/SummaryStage.swift",
  "apps/ios/ArdiaUI/Sources/ArdiaBrowsing/Research/ResearchView.swift",
  "apps/ios/ArdiaUI/Sources/ArdiaIntegration/Snippets/PageSummarySnippet.swift",
];
const PAGE_TEXT = /(?<![\w.])(?:article\.title|session\.query|chip\.title|row\.info|title|lead|label|caption|line|text)\b(?!\s*:)/g;

const maskStrings = (source) =>
  source.replace(/"""[\s\S]*?"""|"(?:\\.|[^"\\\n])*"/g, (text) => text.replace(/[^\n]/g, " "));

const closing = (code, open) => {
  const pair = code[open] === "(" ? "()" : "{}";
  for (let at = open, depth = 0; at < code.length; at++) {
    if (code[at] === pair[0]) depth++;
    else if (code[at] === pair[1] && --depth === 0) return at;
  }
  return code.length;
};

const calls = (code, name) =>
  [...code.matchAll(new RegExp(`(?<![\\w.])${name}\\s*\\(`, "g"))].map((match) => {
    const open = match.index + match[0].length - 1;
    const end = closing(code, open);
    return { start: match.index, end, given: code.slice(open + 1, end) };
  });

const shownPageText = (source) => {
  const code = maskStrings(withoutComments(source, "page.swift"));
  const wrappers = calls(code, "InReadingDirection").flatMap(({ start, end, given }) => {
    const block = code.slice(end + 1).match(/^\s*\{/);
    return block ? [{ start, end: closing(code, end + block[0].length), given }] : [];
  });
  return calls(code, "Text").flatMap(({ start, given }) => {
    const words = [...given.matchAll(PAGE_TEXT)].map(([word]) => word);
    const nearest = wrappers.filter((wrapper) => wrapper.start < start && start < wrapper.end).at(-1);
    return words.slice(0, 1).map((word) => ({ word, kept: nearest?.given.trim() === word }));
  });
};

const directionViolations = (source) => {
  const code = maskStrings(withoutComments(source, "ReadingDirection.swift"));
  const found = [];
  for (const kind of ["uppercaseLetter", "lowercaseLetter", "titlecaseLetter", "modifierLetter", "otherLetter"]) {
    if (!new RegExp(`\\b${kind}\\b`).test(code)) found.push(`ReadingDirection must include Unicode category .${kind}`);
  }
  const bidiCalls = calls(code, "CFAttributedStringGetBidiLevelsAndResolvedDirections");
  if (!bidiCalls.length) {
    found.push("ReadingDirection must call CFAttributedStringGetBidiLevelsAndResolvedDirections");
  } else {
    const bases = new Set(bidiCalls.map(({ given }) => given.split(",")[2]?.trim()));
    if (!bases.has("0") || !bases.has("1")) {
      found.push("ReadingDirection must query CFAttributedStringGetBidiLevelsAndResolvedDirections with both base directions 0 and 1");
    }
  }
  if (!/\brightToLeft\s*>=\s*leftToRight\b/.test(code)) {
    found.push("ReadingDirection must resolve ties to right-to-left");
  }
  const viewMatch = code.match(/\bstruct\s+InReadingDirection\b[^{]*\{/);
  if (!viewMatch) {
    found.push("InReadingDirection is missing");
  } else {
    const open = viewMatch.index + viewMatch[0].length - 1;
    const body = code.slice(open, closing(code, open) + 1);
    if (!/@Environment\(\s*\\\.layoutDirection\s*\)/.test(body)) {
      found.push("InReadingDirection must read @Environment(\\.layoutDirection)");
    }
    if (!/\.environment\(\s*\\\.layoutDirection\s*,\s*direction\s*\?\?\s*fallback\s*\)/.test(body)) {
      found.push("InReadingDirection must fall back to the environment layoutDirection");
    }
    if (!/\.multilineTextAlignment\(\s*\.leading\s*\)/.test(body)) {
      found.push("InReadingDirection must align multiline text to .leading");
    }
    if (!/\.writingDirection\(\s*strategy:\s*\.layoutBased\s*\)/.test(body)) {
      found.push("InReadingDirection must use .writingDirection(strategy: .layoutBased)");
    }
  }
  return found;
};

const validDirectionFixture = [
  "public nonisolated enum ReadingDirection {",
  "  private static func isLetter(_ scalar: Unicode.Scalar) -> Bool {",
  "    switch scalar.properties.generalCategory {",
  "    case .uppercaseLetter, .lowercaseLetter, .titlecaseLetter, .modifierLetter, .otherLetter: true",
  "    default: false",
  "    }",
  "  }",
  "  private static func resolve() -> LayoutDirection? {",
  "    _ = CFAttributedStringGetBidiLevelsAndResolvedDirections(attributed, range, 0, &ltrLevels, &ltrBase)",
  "    _ = CFAttributedStringGetBidiLevelsAndResolvedDirections(attributed, range, 1, &rtlLevels, &rtlBase)",
  "    if leftToRight == 0 && rightToLeft == 0 { return nil }",
  "    return rightToLeft >= leftToRight ? .rightToLeft : .leftToRight",
  "  }",
  "}",
  "public struct InReadingDirection<Content: View>: View {",
  "  @Environment(\\.layoutDirection) private var fallback",
  "  public var body: some View {",
  "    content",
  "      .environment(\\.layoutDirection, direction ?? fallback)",
  "      .multilineTextAlignment(.leading)",
  "      .writingDirection(strategy: .layoutBased)",
  "  }",
  "}",
].join("\n");

test("text from a page or a query keeps its own side on iOS (#20427)", () => {
  const shown = VIEW_FILES.flatMap((path) =>
    shownPageText(read(path)).map((entry) => ({ path, ...entry })),
  );
  assert.ok(shown.length >= 19, `only ${shown.length} were found`);
  assert.deepEqual(
    shown.filter(({ kept }) => !kept).map(({ path, word }) => `${path}: ${word}`),
    [],
    "wrap the Text in InReadingDirection(that same text), or Hebrew and Arabic start on the left",
  );
  assert.deepEqual(directionViolations(read(DIRECTION_FILE)), []);
});

test("the iOS direction check rejects unwrapped page text and broken classifiers", () => {
  const kept = (code) => shownPageText(code).map((entry) => entry.kept);
  assert.deepEqual(kept("Text(article.title)"), [false]);
  assert.deepEqual(kept("Text(text)"), [false]);
  assert.deepEqual(kept("Text(lead)"), [false]);
  assert.deepEqual(kept("Text(label)"), [false]);
  assert.deepEqual(kept("Text(row.info)"), [false]);
  assert.deepEqual(kept("Text(session.query)"), [false]);
  assert.deepEqual(kept("Text(chip.title)"), [false]);
  assert.deepEqual(kept("Text(cited(text))"), [false]);
  assert.deepEqual(kept("Text(caption)"), [false]);
  assert.deepEqual(kept("Text(line)"), [false]);
  assert.deepEqual(kept("InReadingDirection(articleTexts) { Text(text) }"), [false]);
  assert.deepEqual(kept("InReadingDirection(title) { Text(title) }\nText(text)"), [true, false]);
  assert.deepEqual(kept("InReadingDirection(articleTexts) { InReadingDirection(text) { Text(text) } }"), [true]);
  assert.deepEqual(kept('Text("Done")\nText(note)\nText(code)'), []);
  assert.deepEqual(directionViolations(validDirectionFixture), []);
  for (const kind of ["uppercaseLetter", "lowercaseLetter", "titlecaseLetter", "modifierLetter", "otherLetter"]) {
    assert.ok(directionViolations(validDirectionFixture.replace(new RegExp(`\\.${kind}(?:,\\s*)?`), "")).length > 0, kind);
  }
  assert.ok(directionViolations(validDirectionFixture.replaceAll("CFAttributedStringGetBidiLevelsAndResolvedDirections", "other")).length > 0);
  assert.ok(directionViolations(validDirectionFixture.replace("range, 1,", "range, 0,")).length > 0);
  assert.ok(directionViolations(validDirectionFixture.replace(">=", ">")).length > 0);
  assert.ok(directionViolations(validDirectionFixture.replace("direction ?? fallback", ".leftToRight")).length > 0);
  assert.ok(directionViolations(validDirectionFixture.replace(".layoutBased", ".default")).length > 0);
});
