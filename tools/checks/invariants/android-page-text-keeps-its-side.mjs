import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const READING = "apps/android/app/src/main/kotlin/com/ardia/android/reading";
const DIRECTION_FILE = `${READING}/ReadingDirection.kt`;
const PAGE_TEXT = /(?<![\w.])(?:(?:session|content|block)\.(?:title|query|text|answer)|title|query|paragraph)\b(?!\s*=)/g;

const maskStrings = (source) =>
  source.replace(/"""[\s\S]*?"""|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'/g, (text) =>
    text.replace(/[^\n]/g, " "),
  );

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
  const code = maskStrings(withoutComments(source, "page.kt"));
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
  const code = maskStrings(withoutComments(source, "ReadingDirection.kt"));
  const found = [];
  if (!/\bCharacter\.isLetter\s*\(/.test(code)) found.push("ReadingDirection must skip non-letters with Character.isLetter(");
  for (const kind of ["DIRECTIONALITY_LEFT_TO_RIGHT", "DIRECTIONALITY_RIGHT_TO_LEFT", "DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC"]) {
    if (!new RegExp(`\\bCharacter\\.${kind}\\b`).test(code)) found.push(`ReadingDirection must handle Character.${kind}`);
  }
  const overloads = [...code.matchAll(/\bfun\s+InReadingDirection\s*\(/g)];
  if (!overloads.length) {
    found.push("InReadingDirection is missing");
  } else {
    for (const match of overloads) {
      const paramEnd = closing(code, match.index + match[0].length - 1);
      const brace = code.slice(paramEnd + 1).match(/^\s*\{/);
      if (!brace) {
        found.push("InReadingDirection must have a block body");
        continue;
      }
      const open = paramEnd + brace[0].length;
      const body = code.slice(open, closing(code, open) + 1);
      if (!/\?:\s*LocalLayoutDirection\.current\b/.test(body)) {
        found.push("InReadingDirection must fall back to LocalLayoutDirection.current");
      }
    }
  }
  return found;
};

const validDirectionFixture = [
  "object ReadingDirection {",
  "    fun of(texts: List<String>): LayoutDirection? {",
  "        var leftToRight = 0",
  "        var rightToLeft = 0",
  "        for (text in texts) {",
  "            text.codePoints().forEach { point ->",
  "                if (!Character.isLetter(point)) return@forEach",
  "                when (Character.getDirectionality(point)) {",
  "                    Character.DIRECTIONALITY_LEFT_TO_RIGHT -> leftToRight += 1",
  "                    Character.DIRECTIONALITY_RIGHT_TO_LEFT, Character.DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC -> rightToLeft += 1",
  "                }",
  "            }",
  "        }",
  "        return null",
  "    }",
  "}",
  "fun InReadingDirection(text: String, content: () -> Unit) {",
  "    val direction = ReadingDirection.of(listOf(text)) ?: LocalLayoutDirection.current",
  "}",
].join("\n");

test("text from a page or a question keeps its own side on Android (#20055)", () => {
  const shown = files(READING, (path) => path.endsWith(".kt")).flatMap((path) =>
    shownPageText(read(path)).map((text) => ({ path, ...text })),
  );
  assert.ok(shown.length >= 7, `only ${shown.length} were found`);
  assert.deepEqual(
    shown.filter(({ kept }) => !kept).map(({ path, word }) => `${path}: ${word}`),
    [],
    "wrap the Text in InReadingDirection(that same text), or Hebrew and Arabic start on the left",
  );
  assert.deepEqual(directionViolations(read(DIRECTION_FILE)), []);
});

test("the check rejects page text on the phone's side and broken classifiers", () => {
  const kept = (code) => shownPageText(code).map((text) => text.kept);
  assert.deepEqual(kept("for (paragraph in content.paragraphs) { Text(paragraph, style = body) }"), [false]);
  assert.deepEqual(kept("Text(content.title.ifBlank { fallback }, color = ink)"), [false]);
  assert.deepEqual(kept("Text(session.query, style = headline)"), [false]);
  assert.deepEqual(kept("Text(citedText(block.text, primary, onCite), style = body)"), [false]);
  assert.deepEqual(kept("InReadingDirection(content.paragraphs + title) { Text(paragraph) }"), [false]);
  assert.deepEqual(kept("InReadingDirection(title) { Text(title) }\nText(paragraph)"), [true, false]);
  assert.deepEqual(kept("InReadingDirection(content.paragraphs + title) { InReadingDirection(paragraph) { Text(paragraph) } }"), [true]);
  assert.deepEqual(kept('AlertDialog(title = { Text("Remove?") }, text = { Text(message) })'), []);
  assert.deepEqual(directionViolations(validDirectionFixture), []);
  assert.ok(directionViolations(validDirectionFixture.replace("if (!Character.isLetter(point)) return@forEach", "")).length > 0);
  assert.ok(directionViolations(validDirectionFixture.replace(", Character.DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC", "")).length > 0);
  assert.ok(directionViolations(validDirectionFixture.replace("Character.DIRECTIONALITY_RIGHT_TO_LEFT, ", "")).length > 0);
  assert.ok(directionViolations(validDirectionFixture.replace(" ?: LocalLayoutDirection.current", "")).length > 0);
});
