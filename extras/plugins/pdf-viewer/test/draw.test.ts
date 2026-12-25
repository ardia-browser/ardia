import assert from "node:assert/strict";
import { test } from "node:test";
import { leafStarts, leavesOf, rectsUnderRead, squash, washesOn, wordsUnder } from "../src/anchor.ts";
import type { TextPage } from "../src/anchor.ts";
import { DRAW_TOOLS, arrowHead, constrained, dashOf, dashed, extentOf, handleAt, handlesFor, innerRect, lineOf, mapped, namedShape, outline, resizedRect, wireOutline, wireShape } from "../src/draw.ts";
import type { DrawStyle, Edges, StrokeStyle } from "../src/draw.ts";
import { TOOL_FACE } from "../src/look.ts";
import { COMMANDS, chordLabel, chordOf, commandFor, keysFor, mergeBindings, rebind, restore, validChord } from "../src/shortcuts.ts";
import { isPicture, parseFlow } from "../src/parse.ts";
import { plainLetter, scriptText, tidyMath } from "../src/scripts.ts";
import type { Run } from "../src/scripts.ts";
import type { Annot } from "../src/types.ts";
import { whenLabel } from "../src/when.ts";

const BOX = { x: 100, y: 200, w: 160, h: 90 };
const PAGE = { w: 612, h: 792 };
const near = (a: number, b: number, off = 1e-6) => assert.ok(Math.abs(a - b) <= off, `${a} vs ${b}`);

test("every outline fills its box exactly, and what is sent names the shape it was", () => {
  for (const shape of ["rect", "diamond", "ellipse"]) {
    for (const edges of ["sharp", "round"] as Edges[]) {
      const box = extentOf(outline(shape, BOX, edges));
      if (shape !== "diamond" || edges === "sharp") {
        near(box.x, BOX.x);
        near(box.h, BOX.h);
      }
      const sent = wireOutline(shape, BOX, edges) as { kind: string; subject?: string };
      if (shape === "ellipse") assert.equal(sent.kind, "circle");
      else assert.deepEqual(namedShape(sent.kind, sent.subject ?? null), { shape, edges });
    }
  }
  assert.deepEqual(namedShape("polygon", "constructor"), { shape: "polygon", edges: "sharp" });
});

test("a stroke style survives being written as dashes at every width", () => {
  for (const width of [0.5, 1, 2, 4, 8, 20]) for (const line of ["solid", "dashed", "dotted"] as StrokeStyle[]) assert.equal(lineOf(dashOf(line, width), width), line, `${line} ${width}`);
});

test("dashes cover the line without running past it", () => {
  const pieces = dashed([[0, 0], [100, 0]], [10, 5]);
  assert.equal(pieces.length, 7);
  assert.deepEqual(pieces[1], [[15, 0], [25, 0]]);
  assert.ok(pieces.every((piece) => piece.every(([x]) => x >= 0 && x <= 100)));
  assert.equal(dashed([[0, 0], [10, 0], [10, 10]], [], true)[0].length, 4);
});

test("Shift squares a box and snaps a line to 15 degrees", () => {
  assert.deepEqual(constrained("rect", { x: 10, y: 10 }, { x: 60, y: -10 }), { x: 60, y: -40 });
  const to = constrained("line", { x: 0, y: 0 }, { x: 100, y: 97 });
  near(to.x, to.y);
  const tip = arrowHead([0, 0], [100, 0], 2);
  assert.deepEqual(tip[1], [100, 0]);
  near(tip[0][1], -tip[2][1]);
});

test("a handle resizes from the opposite side, inside the page, and keeps shape when asked", () => {
  assert.deepEqual(resizedRect(BOX, "e", 40, 99, false, PAGE), { ...BOX, w: 200 });
  assert.deepEqual(resizedRect(BOX, "nw", 900, 900, false, PAGE), { x: 254, y: 284, w: 6, h: 6 });
  const kept = resizedRect(BOX, "se", 80, 0, true, PAGE);
  near(kept.w / kept.h, BOX.w / BOX.h);
  for (const handle of handlesFor("square", false)) {
    const rect = resizedRect(BOX, handle, 5000, 5000, handle.length === 2, PAGE);
    assert.ok(rect.x >= -1e-6 && rect.y >= -1e-6 && rect.x + rect.w <= PAGE.w + 1e-6 && rect.y + rect.h <= PAGE.h + 1e-6, handle);
  }
  assert.equal(handleAt(BOX, handlesFor("square", false), [], { x: 262, y: 292 }, 6), "se");
  assert.equal(handleAt(BOX, handlesFor("line", true), [[100, 200], [260, 290]], { x: 101, y: 199 }, 6), "from");
  assert.equal(handleAt(BOX, handlesFor("image", false), [], { x: 180, y: 200 }, 6), null, "a picture has only corners");
  assert.deepEqual(mapped([[100, 200], [260, 290]], BOX, { x: 0, y: 0, w: 80, h: 45 }), [[0, 0], [80, 45]]);
  assert.deepEqual(innerRect(BOX, { width: 4, strokes: [] }), { x: 102, y: 202, w: 156, h: 86 });
});

test("a sketch is sent with its look, and lines carry their ends", () => {
  const style: DrawStyle = { stroke: "#e03131", fill: "", width: 2, line: "solid", edges: "round", opacity: 1 };
  const line = wireShape(3, { shape: "line", from: { x: 9, y: 8 }, to: { x: 1, y: 2 }, style });
  assert.deepEqual([line.page, line.kind, line.start, line.end, line.dash], [3, "line", [9, 8], [1, 2], []]);
  assert.equal("fillColor" in wireShape(0, { shape: "ellipse", from: { x: 0, y: 0 }, to: { x: 9, y: 9 }, style }), false);
});

test("every tool has a face, a command and Excalidraw's keys", () => {
  for (const tool of DRAW_TOOLS) assert.ok(TOOL_FACE[tool].icon && COMMANDS.some((command) => command.id === `tool.${tool}`), tool);
  const all = COMMANDS.flatMap((command) => command.keys);
  assert.equal(new Set(all).size, all.length, "no two commands share a default");
  assert.ok(all.every(validChord));
  assert.equal(new Set(COMMANDS.map((command) => command.id)).size, COMMANDS.length);
});

test("chords read the same on every keyboard and label for the platform", () => {
  const event = (key: string, on: string[] = [], keyChar: string | null = null) => ({ key, keyChar, modifiers: { shift: on.includes("shift"), control: on.includes("control"), alt: on.includes("alt"), platform: on.includes("platform") } });
  assert.equal(chordOf(event("z", ["platform", "shift"]), true), "shift+mod+z");
  assert.equal(chordOf(event("z", ["control", "shift"]), false), "shift+mod+z");
  assert.equal(chordOf(event("+", ["platform", "shift"]), true), "mod+=");
  assert.equal(chordOf(event("shift", ["shift"]), true), null, "a modifier alone isn't a shortcut");
  assert.equal(chordOf(event("/", ["shift"], "?"), true), "shift+/");
  assert.equal(chordLabel("shift+mod+z", true), "⇧⌘Z");
  assert.equal(chordLabel("shift+mod+z", false), "Ctrl+Shift+Z");
  assert.equal(chordLabel("shift+/", true), "?");
  for (const chord of ["escape", "mod+enter", "tab", "", 7, "hyper+x"]) assert.equal(validChord(chord), false, `${chord}`);
});

test("no sequence of rebinding and resetting leaves one key on two commands", () => {
  const chords = ["r", "m", "mod+z", "x"];
  const some = ["tool.rect", "tool.highlight", "undo"];
  const seen = new Set<string>();
  const visit = (bindings: Record<string, string[]>, depth: number) => {
    const state = JSON.stringify(bindings);
    if (depth > 4 || seen.has(`${depth}${state}`)) return;
    seen.add(`${depth}${state}`);
    const used = COMMANDS.flatMap((command) => keysFor(command, bindings));
    assert.equal(new Set(used).size, used.length, state);
    assert.deepEqual(mergeBindings(JSON.parse(state)), bindings, "saved shortcuts load back unchanged");
    for (const id of some) {
      visit(restore(bindings, id), depth + 1);
      for (const chord of [...chords, null]) {
        const next = rebind(bindings, id, chord);
        if (chord) assert.equal(commandFor(chord, next)?.id, id);
        visit(next, depth + 1);
      }
    }
  };
  visit({}, 0);
  assert.ok(seen.size > 100);
  assert.deepEqual(mergeBindings({ "tool.rect": ["escape", 4], nope: ["x"], constructor: ["y"] }), { "tool.rect": [] });
});

const LINES = ["The direc-", "tors and offi-", "cers agree"];
function textPage(): TextPage {
  const chars: TextPage["chars"] = [];
  const lines: TextPage["lines"] = [];
  LINES.forEach((line, row) => {
    const start = chars.length;
    [...line].forEach((text, i) => chars.push({ text, rect: { x: 50 + i * 6, y: 100 + row * 16, w: 6, h: 12 } }));
    lines.push({ rect: { x: 50, y: 100 + row * 16, w: line.length * 6, h: 12 }, start, end: chars.length });
  });
  return { chars, lines };
}

test("words picked in Read find their place on the page through line breaks and hyphens", () => {
  const text = textPage();
  const leaves = leavesOf("Title", [{ kind: "paragraph", text: "The directors and officers agree", level: 0, page: 0 }]);
  const rects = rectsUnderRead(text, leaves, [{ order: 1, start: 4, end: 17, text: "directors and" }]);
  assert.deepEqual(rects.map((rect) => [rect.x, rect.y]), [[74, 100], [50, 116]]);
  assert.deepEqual(rectsUnderRead(text, leaves, [{ order: 1, start: 0, end: 4, text: "zzzz" }]), []);
  const annot = { id: "0:0", index: 0, kind: "highlight", page: 0, rects, color: "#ffd400", contents: "", author: null, modified: null, resolved: false, replies: [], thread: [] } as Annot;
  const [wash] = washesOn(text, leaves, [annot]).get(1) ?? [];
  assert.equal("The directors and officers agree".slice(wash.start, wash.end), "directors and", "and a mark finds its way back");
});

test("repeated paragraphs are told apart and lists are read line by line", () => {
  const page = squash("same same other");
  const leaves = leavesOf("T", [{ kind: "paragraph", text: "same", level: 0, page: 0 }, { kind: "list", text: "- same\n- other", level: 0, page: 0 }]);
  assert.deepEqual(leaves.map((leaf) => leaf.text), ["T", "same", "same", "other"]);
  assert.deepEqual([...leafStarts(page, leaves.slice(1)).values()], [0, 4, 8]);
});

test("a heading that repeats the first word of a paragraph is found at the heading", () => {
  const page = squash("Alpha beta. Alpha");
  const leaves = leavesOf("T", [{ kind: "heading", text: "Alpha", level: 1, page: 0 }, { kind: "paragraph", text: "Alpha beta.", level: 0, page: 0 }]);
  assert.deepEqual([...leafStarts(page, leaves.slice(1))], [[leaves[1].order, 10], [leaves[2].order, 0]]);
});

test("a point on the page takes the whole word under it, or nothing in a gap", () => {
  const text = textPage();
  assert.deepEqual(wordsUnder(text, { x: 60, y: 104, w: 1, h: 1 }).map((rect) => [rect.x, rect.w]), [[50, 18]]);
  assert.deepEqual(wordsUnder(text, { x: 400, y: 104, w: 1, h: 1 }), []);
  assert.deepEqual(wordsUnder(text, { x: 60, y: 500, w: 1, h: 1 }), []);
});

test("a comment's time reads like a person would say it", () => {
  const now = new Date(2026, 11, 24, 15, 30).getTime();
  const at = (...parts: [number, number, number, number, number]) => new Date(...parts).toISOString();
  assert.equal(whenLabel(at(2026, 11, 24, 15, 30), now), "Just now");
  assert.equal(whenLabel(at(2026, 11, 24, 15, 5), now), "25 min ago");
  assert.equal(whenLabel(at(2026, 11, 24, 9, 4), now), "9:04 AM Today");
  assert.equal(whenLabel(at(2026, 11, 20, 0, 4), now), "12:04 AM Dec 20");
  assert.equal(whenLabel(at(2025, 2, 1, 12, 0), now), "Mar 1, 2025");
  assert.equal(whenLabel("nonsense", now), "");
  assert.equal(whenLabel(null, now), "");
});

test("subscripts and superscripts read as such, and unmapped letters keep a plain mark", () => {
  const read = (...runs: Run[]) => scriptText(runs);
  assert.equal(read(["Furtak ,", 0], ["9,10", 1]), "Furtak ,⁹,\u2009¹⁰", "a raised list of numbers");
  assert.equal(read(["Golubchik ,", 0], ["1★", 1]), "Golubchik ,¹★");
  assert.equal(read(["𝑅", 0], ["e", -1], [" = 𝑟", 0], ["1/2", -1], [" (𝑏", 0], ["𝑛", -1], [")", 0], ["𝑛", 1]), "𝑅ₑ = 𝑟₁/₂ (𝑏ₙ)ⁿ");
  assert.equal(read(["10", 0], ["−3", 1]), "10⁻³");
  assert.equal(read(["3𝑎", 0], ["cat", -1], [" around", 0]), "3𝑎_cat around");
  assert.equal(read(["images", 0], ["1", 1], [".", 0]), "images¹.");
  assert.equal(read(["0.04", 0], ["′′", 1]), "0.04′′");
  assert.equal(tidyMath("(𝜖,𝑟, 𝜙, 𝑛,𝑥)\ufe04"), "(𝜖, 𝑟, 𝜙, 𝑛, 𝑥)");
  for (const [math, letter] of [["𝑎", "a"], ["𝐙", "Z"], ["ℎ", "h"], ["𝟗", "9"], ["𝛼", "α"], ["𝜙", "ϕ"], ["₂", "2"], ["ⁿ", "n"], ["q", "q"]]) assert.equal(plainLetter(math), letter);
});

test("a selection over set scripts still finds its words on the page", () => {
  const line = "with 𝑅2 = 𝑥 + 𝑦0 here";
  const chars = [...line].map((text, i) => ({ text, rect: { x: 50 + i * 6, y: 100, w: 6, h: 12 } }));
  const page: TextPage = { chars, lines: [{ rect: { x: 50, y: 100, w: chars.length * 6, h: 12 }, start: 0, end: chars.length }] };
  const shown = "with 𝑅² = 𝑥 + 𝑦₀ here";
  const leaves = leavesOf("T", [{ kind: "paragraph", text: shown, level: 0, page: 0 }]);
  const start = shown.indexOf("𝑅");
  const end = shown.indexOf(" here");
  const [rect] = rectsUnderRead(page, leaves, [{ order: 1, start, end, text: shown.slice(start, end) }]);
  assert.deepEqual([rect.x, rect.w], [50 + 5 * 6, 11 * 6]);
});

test("the engine's flow reads as titles, equations and pictures", () => {
  const flow = parseFlow({ blocks: [{ kind: "title", page: 0, text: "Paper" }, { kind: "formula", page: 1, text: "x = y", number: "(3)", region: { page: 1, rect: [10, 20, 90, 30] } }, { kind: "figure", page: 1, text: "", region: { page: 1, rect: [0, 0, 200, 100] } }, { kind: "table", page: 1, text: "a\tb" }, { kind: "paragraph", page: 1, text: "", spans: [["x", 0], ["2", 1]] }] });
  assert.deepEqual(flow.map((block) => [block.kind, block.text, isPicture(block)]), [["title", "Paper", false], ["formula", "x = y", true], ["figure", "", true], ["table", "a\tb", false], ["paragraph", "x²", false]]);
  assert.deepEqual([flow[1].number, flow[1].rect], ["(3)", { x: 10, y: 20, w: 90, h: 30 }]);
  assert.deepEqual(leavesOf("File", flow).map((leaf) => [leaf.block, leaf.text]), [[0, "Paper"], [3, "a\tb"], [4, "x²"]], "a picture has no words to pick");
});
