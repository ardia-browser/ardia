import { test } from "node:test";
import assert from "node:assert/strict";

import { rectsUnderRead } from "../src/anchor.ts";
import { offsetsOf } from "../src/face.ts";
import { hitText, layoutPage, markRects, partOf, rangeAt, spanOf, wrapLines } from "../src/read-text.ts";
import type { Grain, PageText, ReadPick } from "../src/read-text.ts";
import { SplitSearch } from "../src/split.ts";
import type { SplitPorts, TabRow } from "../src/split.ts";
import { Registry } from "../src/store.ts";
import type { Services } from "../src/store.ts";

const PROSE = "The directors and officers agree that nothing on screen should ever wait for something off screen, however long the document is.";

test("letters are measured as the system font sets them", () => {
  const known: Array<[string, number, number]> = [
    ["The quick brown fox jumps over the lazy dog, twice.", 14, 334.2227],
    ["The quick brown fox jumps over the lazy dog, twice.", 17, 393.1416],
    ["The quick brown fox jumps over the lazy dog, twice.", 24, 526.0232],
  ];
  for (const [text, size, width] of known) assert.ok(Math.abs(offsetsOf(text, size, "regular")[text.length] - width) < 0.6, `${size}: ${offsetsOf(text, size, "regular")[text.length]}`);
  const odd = offsetsOf("a\u{1f600}b\t漢", 17, "regular");
  assert.equal(odd[1], odd[2], "half of a pair has no width of its own");
  for (let i = 1; i < odd.length; i++) assert.ok(odd[i] >= odd[i - 1]);
});

test("lines break between words, keep every letter and fit the column", () => {
  for (const width of [80, 240, 660]) {
    const text = `${PROSE} ${"x".repeat(200)} a-very-long-hyphenated-thing\nnext line`;
    const offsets = offsetsOf(text, 17, "regular");
    const lines = wrapLines(text, offsets, width);
    let end = 0;
    for (const line of lines) {
      assert.match(text.slice(end, line.start), /^[ \n]*$/);
      assert.ok(offsets[line.end] - offsets[line.start] <= width + 0.01 || line.end - line.start === 1);
      end = line.end;
    }
    assert.equal(end, text.length);
  }
});

const block = (kind: string, text: string, extra = {}) => ({ kind, text, level: 1, page: 0, ...extra });

function page(): PageText {
  const blocks = [block("heading", "Rendering"), block("paragraph", PROSE), block("list", "first\nsecond"), block("figure", "", { rect: { x: 0, y: 0, w: 100, h: 50 } }), block("code", "a = 1\nb = 2")];
  const lines = new Map(blocks.map((entry, at) => [entry, entry.kind === "figure" ? [] : (entry.kind === "list" ? entry.text.split("\n") : [entry.text]).map((text, k) => ({ order: at * 10 + k + 1, block: at, page: 0, text }))]));
  return layoutPage({ page: 0, title: { order: 0, block: -1, page: 0, text: "A Paper" }, author: true, blocks, leavesOf: (entry) => lines.get(entry) ?? [], size: 17, body: 10, column: 660 });
}

const drag = (from: [number, number], to: [number, number], grain: Grain = "char", at = page()) => {
  const ends = [from, to].map(([x, y]) => {
    const hit = hitText(at.boxes, x, y);
    assert.ok(hit);
    return rangeAt(hit, at.boxes.find((box) => box.leaf.order === hit.order)?.leaf.text ?? "", grain);
  });
  const pick: ReadPick = { from: ends[0], to: ends[1], grain };
  const span = spanOf(pick);
  return { span, text: span ? at.boxes.map((box) => ({ box, part: partOf(span, box.leaf) })).filter(({ part }) => part).map(({ box, part }) => box.leaf.text.slice(part?.start, part?.end)).join("|") : "" };
};

const spot = (at: PageText, order: number, index: number): [number, number] => {
  const box = at.boxes.find((entry) => entry.leaf.order === order);
  assert.ok(box);
  const line = box.lines.findIndex((entry) => index >= entry.start && index <= entry.end);
  return [box.x + box.offsets[index] - box.offsets[box.lines[line].start], box.y + (line + 0.5) * box.line];
};

test("a drag takes exactly the letters it crosses, both ways, across blocks", () => {
  const at = page();
  const from = PROSE.indexOf("directors");
  const to = from + "directors and off".length;
  assert.equal(drag(spot(at, 11, from), spot(at, 11, to)).text, "directors and off");
  assert.equal(drag(spot(at, 11, to), spot(at, 11, from)).text, "directors and off");
  assert.equal(drag(spot(at, 1, 6), spot(at, 21, 3)).text, `ing|${PROSE}|fir`);
  assert.equal(drag(spot(at, 41, 6), spot(at, 41, 11)).text, "b = 2");
});

test("a click takes nothing, two take the word and three the paragraph", () => {
  const at = page();
  const inside = spot(at, 11, PROSE.indexOf("officers") + 3);
  assert.equal(drag(inside, inside).span, null);
  assert.equal(drag(inside, inside, "word").text, "officers");
  assert.equal(drag(inside, inside, "block").text, PROSE);
  const later = spot(at, 11, PROSE.indexOf("nothing") + 2);
  assert.equal(drag(later, inside, "word").text, "officers agree that nothing", "it keeps the word it began on");
  const [, y] = inside;
  assert.equal(drag([-50, y], [5000, y]).text, PROSE.slice(0, at.boxes.find((box) => box.leaf.order === 11)?.lines[0].end), "past either side is the line's end");
});

test("what's marked covers the picked letters line by line and nothing else", () => {
  const box = page().boxes.find((entry) => entry.leaf.order === 11);
  assert.ok(box && box.lines.length > 1);
  const all = markRects(box, 0, PROSE.length);
  assert.equal(all.length, box.lines.length);
  assert.ok(all.every((rect) => rect.h === box.line && rect.w <= 660));
  const [word] = markRects(box, 4, 13);
  assert.ok(Math.abs(word.x - box.offsets[4]) < 1e-9 && Math.abs(word.w - (box.offsets[13] - box.offsets[4])) < 1e-9);
  assert.deepEqual(markRects(box, 5, 5), []);
});

const turn = async () => {
  for (let i = 0; i < 8; i++) await new Promise((done) => setImmediate(done));
};

async function reading(extra: Partial<Services> = {}, count = 200) {
  const timers = new Map<number, () => void>();
  let next = 1;
  const engine = { onTile: () => () => true, onFind: () => () => true, onRestart: () => () => true, request: async (method: string, params: Record<string, unknown> = {}) => (method === "open" ? { docId: "d", pages: Array.from({ length: count }, () => [612, 792]) } : method === "flow" ? { bodySize: 10, blocks: ((params.pages as number[] | undefined) ?? Array.from({ length: count }, (_, at) => at)).flatMap((at) => [0, 1, 2].map(() => ({ kind: "paragraph", page: at, text: `Page ${at + 1}. ${PROSE}` }))) } : {}) };
  const services = { engine, drawsText: true, stagingPath: async (name: string) => name, remove: async () => {}, readPref: async () => null, writePref: async () => {}, copy: async () => {}, searchBeside: async () => {}, now: () => 1e6, defer: (run: () => void) => (timers.set(next, run), next++), cancel: (id: number) => timers.delete(id), ...extra } as unknown as Services;
  const registry = new Registry(services);
  const doc = registry.open("t", "file:///a.pdf");
  await turn();
  doc.setViewport({ scrollTop: 0, scrollLeft: 0, viewportWidth: 900, viewportHeight: 760, scaleFactor: 2 });
  doc.goToPage(Math.min(100, count - 1));
  await doc.setMode("read");
  await turn();
  const tick = async () => {
    const due = [...timers.values()];
    timers.clear();
    for (const run of due) run();
    await turn();
  };
  return { doc, tick, registry };
}

test("Read shows its options only once words are picked, and a click or Escape puts them away", async () => {
  const { doc } = await reading();
  const page = doc.pageText(100);
  assert.deepEqual(doc.readMeasures(), [], "heights are known without hidden copies");
  const first = doc.readRun.first;
  const base = doc.readTopOf(100);
  const box = page.boxes[0];
  const y = base + box.y + 5;
  const x = (index: number) => box.offsets[index];
  assert.equal(doc.pressRead(first, x(4), y, 1, false), true);
  assert.equal(doc.readSelection, null, "a press alone picks nothing");
  doc.dragRead(first, x(12), y, true);
  assert.equal(doc.readSelection?.text, box.leaf.text.slice(4, 12));
  assert.equal(doc.readSelection?.pressed, true);
  doc.releaseRead();
  assert.equal(doc.readSelection?.pressed, false);
  doc.pressRead(first, x(30), y, 1, true);
  doc.releaseRead();
  assert.equal(doc.readSelection?.text, box.leaf.text.slice(4, 30), "Shift extends it");
  doc.pressRead(first, x(2), y, 1, false);
  doc.releaseRead();
  assert.equal(doc.readSelection, null);
  doc.pressRead(first, x(2), y, 2, false);
  doc.releaseRead();
  assert.equal(doc.readSelection?.text, "Page");
  assert.equal(doc.escape(), true);
  assert.equal(doc.readSelection, null);
  assert.equal(doc.mode, "read");
});

test("dragging past the edge scrolls on and keeps picking until it's let go", async () => {
  const { doc, tick } = await reading();
  const first = doc.readRun.first;
  const box = doc.pageText(100).boxes[0];
  doc.pressRead(first, 0, doc.readTopOf(100) + box.y + 5, 1, false);
  const start = doc.readTop;
  const y = () => doc.readTop + 740 - doc.readRun.y;
  doc.dragRead(doc.readRun.first, 300, y(), true);
  const before = doc.readSelection?.text.length ?? 0;
  for (let i = 0; i < 80; i++) await tick();
  assert.ok(doc.readTop > start + 800, `${doc.readTop - start}`);
  assert.ok((doc.readSelection?.text.length ?? 0) > before);
  assert.ok(doc.readSelection?.text.startsWith("Page 101."));
  doc.releaseRead();
  const rest = doc.readTop;
  for (let i = 0; i < 5; i++) await tick();
  assert.equal(doc.readTop, rest);
});

function browser(options: { native?: boolean; refuses?: boolean; engines?: unknown } = {}) {
  const log: string[] = [];
  const rows: TabRow[] = [{ id: "pdf", windowId: "w", profile: "p", splitId: null }];
  const ports: SplitPorts = {
    tabs: () => rows,
    open: async (url, params) => {
      log.push(`open ${url} ${params.windowId} ${params.profile} ${params.background}`);
      rows.push({ id: `s${rows.length}`, windowId: "w", profile: "p", splitId: null });
      return rows.at(-1)?.id ?? null;
    },
    activate: async (tab) => log.push(`show ${tab}`),
    call: async (method, params) => {
      if (method === "search.engines") return options.engines ?? [{ url: "https://g.test/?q=%s", default: false }, { url: "https://k.test/s?q=%s&x=1", default: true }];
      if (method === "tabs.navigate") return log.push(`go ${params.tab} ${params.url}`);
      log.push(`${method} ${(params.tabs as string[]).join("+")}`);
      if (options.refuses) throw new Error("no");
      for (const row of rows) if ((params.tabs as string[]).includes(row.id)) row.splitId = "split";
      return {};
    },
    ...(options.native ? { searchUrl: (query: string) => `https://n.test/${query}`, openInSplit: async (url: string) => (log.push(`split ${url}`), { tabId: "n" }) } : {}),
  };
  return { log, rows, search: new SplitSearch(ports) };
}

test("a search opens beside the PDF in the user's own search engine", async () => {
  const { log, search } = browser();
  await search.search("pdf", "a & b");
  assert.deepEqual(log, ["open https://k.test/s?q=a%20%26%20b&x=1 w p true", "splits.create pdf+s1"]);
  await search.search("pdf", "next");
  assert.equal(log.at(-1), "go s1 https://k.test/s?q=next&x=1", "the next search reuses that pane");
});

test("a search still opens where a split can't be made, and a newer Ardia makes its own", async () => {
  const refused = browser({ refuses: true, engines: "?" });
  await refused.search.search("pdf", "x");
  assert.deepEqual(refused.log, ["open https://www.google.com/search?q=x w p true", "splits.create pdf+s1", "show s1"]);
  const joined = browser();
  joined.rows[0].splitId = "other";
  await joined.search.search("pdf", "x");
  assert.deepEqual(joined.log.slice(1), ["show s1"], "a split the user made is left alone");
  const native = browser({ native: true });
  await native.search.search("pdf", "x");
  assert.deepEqual(native.log, ["split https://n.test/x"]);
});

test("Escape is asked for only while there's something to put away", async () => {
  const { doc } = await reading();
  assert.equal(doc.canEscape(), false, "reading alone leaves Escape to Ardia");
  const box = doc.pageText(100).boxes[0];
  doc.pressRead(doc.readRun.first, 2, doc.readTopOf(100) + box.y + 5, 2, false);
  doc.releaseRead();
  assert.equal(doc.canEscape(), true);
  doc.escape();
  assert.deepEqual([doc.readSelection, doc.canEscape(), doc.mode], [null, false, "read"]);
});

test("selecting everything in Read reads each page once, however many blocks it has", async () => {
  const { doc } = await reading();
  await doc.selectAll();
  assert.ok((doc.readSelection?.parts.length ?? 0) >= 48);
  const chars = [...`${PROSE} `.repeat(400)].map((text, at) => ({ text, rect: { x: at, y: 0, w: 1, h: 10 } }));
  const leaves = Array.from({ length: 400 }, (_, at) => ({ order: at, block: at, page: 0, text: PROSE }));
  const parts = leaves.map((leaf) => ({ order: leaf.order, start: 0, end: PROSE.length, text: PROSE }));
  const began = performance.now();
  const rects = rectsUnderRead({ chars, lines: [{ rect: { x: 0, y: 0, w: chars.length, h: 10 }, start: 0, end: chars.length }] }, leaves, parts);
  assert.equal(rects.length, 400);
  assert.ok(performance.now() - began < 1500, `${performance.now() - began}`);
});

test("a short document mounts only what's near, keeps its place at a new size and scrolls without redrawing", async () => {
  const pages = 25;
  let draws = 0;
  const { doc, tick } = await reading({}, pages);
  doc.goToPage(12);
  await tick();
  assert.equal(doc.readWhole(), true);
  assert.ok(doc.readRun.first > 0 && doc.readRun.end < pages, JSON.stringify(doc.readRun));
  const top = doc.readRun.y + doc.readTopOf(12);
  assert.ok(Math.abs(doc.readTop - top) < 80, "Read opens at the page asked for");
  const whole = doc.readRun.y + Array.from({ length: doc.readRun.end - doc.readRun.first }, (_, at) => doc.pageText(doc.readRun.first + at).height).reduce((sum, high) => sum + high, 0) + doc.readTail();
  doc.stepReadSize(1);
  doc.noteReadScroll({ scrollTop: doc.readTop, viewportWidth: 900, viewportHeight: 700 });
  await tick();
  assert.ok(Math.abs(doc.readTop - doc.readRun.y - doc.readTopOf(12)) < 120, "a bigger size keeps the page in view");
  doc.stepReadSize(-1);
  doc.noteReadScroll({ scrollTop: doc.readTop, viewportWidth: 900, viewportHeight: 700 });
  await tick();
  doc.bind("counts", () => draws++);
  for (let i = 0; i < 60; i++) {
    doc.noteReadScroll({ scrollTop: doc.readTop + 4, viewportWidth: 900, viewportHeight: 700 });
    await tick();
  }
  assert.ok(draws <= 3, `${draws} redraws over 240 points`);
  const later = doc.readRun.y + Array.from({ length: doc.readRun.end - doc.readRun.first }, (_, at) => doc.pageText(doc.readRun.first + at).height).reduce((sum, high) => sum + high, 0) + doc.readTail();
  assert.ok(Math.abs(whole - later) < 1e-6, "the document never changes length");
});
