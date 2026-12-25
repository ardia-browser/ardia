import { test } from "node:test";
import assert from "node:assert/strict";

import { hexOf, hsvOf, keptHsv, parseHex, wheelPick, wheelSpot } from "../src/color.ts";
import { FIRST_LETTERS, forgetGlyphs, learnGlyphs, strangers, undrawable } from "../src/glyphs.ts";
import { LINE, RISE, TEXT_PAD, boxOfText, caretNear, caretSpot, keptRoom, linesOf, resizedText, shapesOf, typeStroke, widthOf } from "../src/typing.ts";
import type { Typed } from "../src/typing.ts";

const plain = { shift: false, control: false, alt: false, platform: false };
const press = (typed: Typed, key: string, mods: Partial<typeof plain> = {}, keyChar: string | null = null) => typeStroke(typed, { key, keyChar, modifiers: { ...plain, ...mods } }, 12, 400) ?? typed;

test("Control moves and deletes by word except on a Mac, and wrapping keeps an emoji whole", () => {
  const at = { text: "one two", caret: 7, anchor: 7 };
  const word = (key: string, mac: boolean) => typeStroke(at, { key, keyChar: null, modifiers: { ...plain, control: true } }, 12, 400, mac);
  assert.equal(word("left", false)?.caret, 4);
  assert.equal(word("backspace", false)?.text, "one ");
  assert.equal(word("left", true)?.caret, 0);
  assert.deepEqual(linesOf("😀😀", 96, 48).map((line) => "😀😀".slice(line.start, line.end)), ["😀", "😀"]);
});

test("letters are as wide as the engine's Helvetica", () => {
  assert.equal(widthOf("Quick (Brown) fox: 12.5% Way", 20).toFixed(1), "272.3");
  assert.equal(widthOf("Second line", 20).toFixed(1), "104.5");
});

test("typing, moving, selecting and deleting behave like a text field", () => {
  let typed: Typed = { text: "", caret: 0, anchor: 0 };
  for (const char of "Hey you") typed = press(typed, char === " " ? "space" : char.toLowerCase(), {}, char);
  assert.deepEqual(typed, { text: "Hey you", caret: 7, anchor: 7 });
  typed = press(typed, "backspace", { alt: true });
  assert.equal(typed.text, "Hey ");
  typed = press(typed, "enter");
  for (const char of "two") typed = press(typed, char, {}, char);
  assert.equal(typed.text, "Hey \ntwo");
  typed = press(typed, "up");
  assert.ok(typed.caret < 4);
  typed = press(typed, "end", { shift: true });
  assert.equal(typed.caret, 4);
  typed = press(press(typed, "a", { platform: true }), "x", {}, "x");
  assert.deepEqual(typed, { text: "x", caret: 1, anchor: 1 }, "typing replaces what's selected");
  const pair = press({ text: "a\u{1f600}", caret: 3, anchor: 3 }, "backspace");
  assert.equal(pair.text, "a", "a pair of halves goes together");
  assert.equal(typeStroke(typed, { key: "s", keyChar: "s", modifiers: { ...plain, platform: true } }, 12, 400), null, "a command isn't typed");
});

test("the box holds its words, and a click lands on the letter under it", () => {
  const text = "The directors agree that nothing should wait\nfor anything";
  const lines = linesOf(text, 12, 120);
  assert.ok(lines.length > 2 && lines.every((line) => line.width <= 120));
  assert.equal(lines.map((line) => text.slice(line.start, line.end)).join(" "), text.replace("\n", " "));
  const box = boxOfText(text, 12, { x: 10, y: 20 }, 120, { w: 612, h: 792 }).rect;
  assert.equal(box.h, lines.length * 12 * LINE + 2 * TEXT_PAD);
  const again = linesOf(text, 12, box.w - 2 * TEXT_PAD);
  assert.deepEqual(again, lines, "the engine wraps the kept box the same way");
  for (const at of [0, 5, 14, 30, text.length]) {
    const spot = caretSpot(text, lines, at, 12);
    assert.equal(caretNear(text, lines, 12, { x: spot.x + 0.01, y: spot.y + 4 }), at);
  }
});

const LETTER = { w: 612, h: 792 };
const WORDS = "Our notes from the first review\nand a second, much longer line that has to wrap somewhere";

test("a box always holds its text: any size, any handle, any drag", () => {
  for (const size of [10, 12, 16, 24, 61.37]) {
    for (const room of [null, 60, 140, 300]) {
      const from = boxOfText(WORDS, size, { x: 150, y: 200 }, room, LETTER).rect;
      const kept = keptRoom(from, WORDS, size, LETTER);
      if (room === null) assert.equal(kept, null, "a box that ends at the page's edge is still as wide as its words");
      assert.deepEqual(boxOfText(WORDS, size, { x: from.x, y: from.y }, kept, LETTER).rect, from, "opening a box again never moves it");
      for (const handle of ["e", "w", "se", "nw", "ne", "sw"]) {
        for (const reach of [-400, -30, 0, 45, 200]) {
          const to = { ...from, w: Math.max(6, from.w + reach), h: from.h };
          const next = resizedText(WORDS, { rect: from, size }, handle, to, LETTER);
          const rows = linesOf(WORDS, next.size, next.rect.w - 2 * TEXT_PAD).length;
          assert.ok(Math.abs(next.rect.h - rows * next.size * LINE - 2 * TEXT_PAD) < 1e-6, `${handle} ${reach} at ${size}: ${next.rect.h}`);
          assert.ok(next.size >= 4 && next.size <= 200);
          if (handle.length === 1) assert.equal(next.size, size, "a side only changes where lines break");
          else assert.equal(rows, linesOf(WORDS, size, from.w - 2 * TEXT_PAD).length, "a corner keeps every line break");
          if (!handle.includes("w")) assert.equal(next.rect.x, from.x);
          else if (next.rect.x > 0) assert.ok(Math.abs(next.rect.x + next.rect.w - from.x - from.w) < 1e-6, "the far side stays put");
        }
      }
    }
  }
});

test("spaces hang past the edge, and nothing typed is lost when a line breaks", () => {
  for (const text of ["one two  three   ", " leading", "a  b", "wwwwwwwwwwwwwwwwwwwwwww", "one\n\ntwo ", "x wwwwwwwwwwwwwwwwwwww y"]) {
    for (const room of [20, 50, 90, 400]) {
      const lines = linesOf(text, 12, room);
      let at = 0;
      for (const line of lines) {
        assert.ok(line.start === at || (line.start === at + 1 && /[ \n]/.test(text[at])), `${JSON.stringify(text)} at ${room}`);
        at = line.end;
      }
      assert.equal(at, text.length);
    }
  }
  const width = widthOf("one two", 12);
  assert.equal(linesOf("one two    ", 12, width).length, 1);
});

test("text is drawn with the engine's own letters, on the whole pixel and quarter of one the engine puts them", () => {
  forgetGlyphs();
  assert.equal(shapesOf("Hi", linesOf("Hi", 10, 90), 10, 2, { x: 0, y: 0 }), null, "no letters yet");
  learnGlyphs("Hi \u{1f600}", { glyphs: { H: [722, [100, 0, 100, -700, 200, -700]], i: [222, [50, 0, 50, -500, 90, -500]], " ": [278, []] } });
  assert.equal(undrawable("Hi \u{1f600}"), "\u{1f600}");
  assert.equal(strangers("Hiya"), "ya");
  const shapes = shapesOf("H i", linesOf("H i", 10, 90), 10, 2, { x: 30, y: 40 })!;
  assert.equal(shapes.length, 2);
  assert.deepEqual(shapes[0][0], [2 * (30 + TEXT_PAD + 1), Math.round(4 * (40 + TEXT_PAD + RISE * 10)) / 2]);
  assert.deepEqual(shapes[1][0], [2 * (30 + TEXT_PAD + 10.5), Math.round(4 * (40 + TEXT_PAD + RISE * 10)) / 2]);
  assert.ok([...FIRST_LETTERS].length <= 400, "asked for in one go");
  forgetGlyphs();
});

test("the wheel gives back the color it was given, and gray keeps its place", () => {
  for (const hex of ["#1971c2", "#ffd400", "#e03131", "#ffffff", "#000000", "#459a00"]) assert.equal(hexOf(hsvOf(hex)), hex);
  const picked = wheelPick({ x: 120, y: 40 }, 146, 0.8);
  const spot = wheelSpot(picked, 146);
  assert.ok(Math.abs(spot.x - 120) < 1e-6 && Math.abs(spot.y - 40) < 1e-6);
  assert.equal(wheelPick({ x: 73, y: 900 }, 146, 1).s, 1, "past the rim stays on it");
  assert.equal(wheelPick({ x: 100, y: 73 }, 146, 0).v, 1, "a pick on black isn't black");
  const gray = { h: 210, s: 0, v: 0.5 };
  assert.deepEqual(keptHsv(hexOf(gray), gray), gray);
  assert.deepEqual([parseHex("FC0"), parseHex(" #1971c2 "), parseHex("#12"), parseHex("red")], ["#ffcc00", "#1971c2", null, null]);
});
