import { test } from "node:test";
import assert from "node:assert/strict";
import type { MarkStyle } from "../src/draw.ts";
import { annotsAt, hitOf } from "../src/marks.ts";
import { Registry } from "../src/store.ts";
import type { DocumentStore, Services } from "../src/store.ts";
import type { Annot, Rect } from "../src/types.ts";

type Mark = { name: string; kind: string; rect: number[]; color: string; contents: string; op: Record<string, unknown> };

const settle = async () => {
  for (let turn = 0; turn < 12; turn++) await new Promise((done) => setImmediate(done));
};

const WORDS = { text: "Read me", x: 160, y: 300 };

function boxOfOp(op: Record<string, unknown>): number[] {
  const half = Number(op.width ?? 0) / 2;
  if (op.type === "shape" && op.rect) {
    const rect = op.rect as Rect;
    return [rect.x - half, rect.y - half, rect.w + 2 * half, rect.h + 2 * half];
  }
  if (op.rect) {
    const rect = op.rect as Rect;
    return [rect.x, rect.y, rect.w, rect.h];
  }
  const points = (op.strokes ? (op.strokes as number[][][]).flat() : op.points ?? [op.start, op.end]) as number[][];
  const [xs, ys] = [points.map(([x]) => x), points.map(([, y]) => y)];
  const [x, y] = [Math.min(...xs) - half, Math.min(...ys) - half];
  return [x, y, Math.max(...xs) + half - x, Math.max(...ys) + half - y];
}

async function paper(old: boolean, seed: Mark[] = []) {
  let marks = seed.slice();
  const past: Mark[][] = [];
  const edits: Record<string, unknown>[] = [];
  const later = new Map<number, () => void>();
  let ticket = 1;
  let clock = 1000;
  const apply = (op: Record<string, unknown>) => {
    past.push(marks);
    edits.push(op);
    if (op.type === "deleteAnnot") {
      marks = marks.filter((_, index) => index !== op.index);
      return null;
    }
    if (op.type === "moveAnnot") {
      const { x, y, w, h } = op.rect as Rect;
      marks = marks.map((mark, index) => (index === op.index ? { ...mark, rect: [x, y, w, h] } : mark));
      return `0:${op.index}`;
    }
    const kind = op.type === "freetext" ? "freetext" : op.type === "ink" ? "ink" : op.kind === "circle" ? "circle" : op.kind === "polygon" ? "polygon" : "square";
    marks = [...marks, { name: String(op.color), kind, rect: boxOfOp(op), color: String(op.color), contents: String(op.text ?? op.contents ?? ""), op }];
    return `0:${marks.length - 1}`;
  };
  const request = async (method: string, params: Record<string, unknown> = {}): Promise<unknown> => {
    if (method === "ping") return old ? { version: "1.0.0" } : null;
    if (method === "open") return { docId: "d1", pages: [[612, 792]], title: "Paper" };
    if (method === "annots") return { annots: marks.map((mark, index) => ({ id: `0:${index}`, index, page: 0, kind: mark.kind, rects: [mark.rect], color: mark.color, contents: mark.contents })) };
    if (method === "annotStyle") {
      const { op } = marks[Number(params.index)];
      return { kind: op.type === "freetext" ? "text" : op.kind ?? op.type, color: op.color, fillColor: op.fillColor ?? null, width: op.width ?? 1, dash: op.dash ?? [], opacity: op.opacity ?? 1, subject: op.subject ?? null, fontSize: op.fontSize ?? null, strokes: [] };
    }
    if (method === "textPage") {
      const chars = [...WORDS.text].map((ch, at) => ({ ch, rect: { x: WORDS.x + at * 7, y: WORDS.y, w: 7, h: 14 } }));
      return { chars, lines: [{ rect: { x: WORDS.x, y: WORDS.y, w: chars.length * 7, h: 14 }, start: 0, end: chars.length }] };
    }
    if (method === "selectText") return { text: "Read", markdown: "Read", page: 0, rects: [[WORDS.x, WORDS.y, 28, 14]] };
    if (method === "undo") {
      marks = past.pop() ?? marks;
      return { changed: [0], dirty: true, canUndo: past.length > 0, canRedo: true };
    }
    if (method !== "edit") return null;
    return { changed: [0], dirty: true, canUndo: true, canRedo: false, annotId: apply(params.op as Record<string, unknown>) };
  };
  const engine = { request, onTile: () => () => {}, onFind: () => () => {}, onRestart: () => () => {} };
  const services = {
    engine,
    download: async () => {},
    stagingPath: async (name: string) => `/staging/${name}`,
    remove: async () => {},
    readPref: async () => null,
    writePref: async () => {},
    copy: async () => {},
    chooseSavePath: async () => null,
    print: async () => {},
    openUrl: async () => {},
    searchBeside: async () => {},
    defer: (run: () => void) => {
      later.set(ticket, run);
      return ticket++;
    },
    cancel: (handle: unknown) => later.delete(handle as number),
    now: () => (clock += 500),
    isDark: () => false,
  } as unknown as Services;
  const doc = new Registry(services).open("tab", "file:///a.pdf");
  const calm = async () => {
    for (let round = 0; round < 4; round++) {
      await settle();
      const due = [...later.values()];
      later.clear();
      for (const run of due) run();
    }
    await settle();
  };
  await calm();
  doc.setViewport({ scrollTop: 0, scrollLeft: 0, viewportWidth: 800, viewportHeight: 900, scaleFactor: 2 });
  await calm();
  return { doc, calm, edits, names: () => marks.map((mark) => mark.name), rects: () => marks.map((mark) => mark.rect) };
}

type Paper = Awaited<ReturnType<typeof paper>>;
const at = (x: number, y: number, clickCount = 1) => ({ page: 0, point: { x, y }, clickCount, shift: false, alt: false, pressed: true });

async function click({ doc, calm }: Paper, x: number, y: number, clickCount = 1) {
  doc.pointerDown(at(x, y, clickCount));
  doc.pointerUp({ ...at(x, y, clickCount), pressed: false });
  await calm();
}

async function drag({ doc, calm }: Paper, from: [number, number], to: [number, number]) {
  doc.pointerDown(at(...from));
  doc.pointerMove(at((from[0] + to[0]) / 2, (from[1] + to[1]) / 2));
  doc.pointerMove(at(...to));
  doc.pointerUp({ ...at(...to), pressed: false });
  await calm();
}

async function draw(page: Paper, tool: "rect" | "ellipse", from: [number, number], to: [number, number], style: Partial<Pick<MarkStyle, "stroke" | "fill">> = {}) {
  page.doc.selectedAnnot = null;
  page.doc.applyStyle({ stroke: "#1971c2", fill: "", width: 2, edges: "sharp", line: "solid", ...style });
  page.doc.setTool(tool);
  await drag(page, from, to);
}

async function type(page: Paper, x: number, y: number, words: string) {
  page.doc.setTool("text");
  page.doc.pointerDown(at(x, y));
  page.doc.typeWords(words);
  await page.doc.commitDraft();
  await page.calm();
}

const kind = (doc: DocumentStore) => doc.selectedAnnot?.kind ?? null;

for (const old of [true, false]) {
  const engine = old ? "0.2.53's engine" : "the new engine";

  test(`text inside a selected square is one click away, and the square stays put: ${engine}`, async () => {
    const page = await paper(old);
    await draw(page, "rect", [100, 100], [400, 260]);
    await type(page, 200, 180, "Hello there");
    await click(page, 100, 150);
    assert.equal(kind(page.doc), "square", "its border picks it");
    const before = JSON.stringify(page.rects());
    const words = page.rects()[1];
    await click(page, words[0] + 12, words[1] + words[3] / 2);
    assert.equal(kind(page.doc), "freetext");
    assert.equal(JSON.stringify(page.rects()), before);
    await click(page, 400, 200);
    assert.equal(kind(page.doc), "square", "and back again");
  });

  test(`the page's own words can be selected inside a selected shape: ${engine}`, async () => {
    for (const tool of ["rect", "ellipse"] as const) {
      const page = await paper(old);
      await draw(page, tool, [60, 200], [400, 420]);
      assert.ok(page.doc.selectedAnnot);
      const before = JSON.stringify(page.rects());
      await click(page, WORDS.x + 10, WORDS.y + 7, 2);
      assert.equal(page.doc.selectedAnnot, null);
      assert.ok(page.doc.selection?.rects.length, `${tool}: the word is selected`);
      assert.equal(JSON.stringify(page.rects()), before);
    }
  });

  test(`a selected hollow shape still moves by its border: ${engine}`, async () => {
    const page = await paper(old);
    await draw(page, "rect", [100, 100], [400, 260]);
    await drag(page, [100, 160], [130, 190]);
    assert.deepEqual(page.rects()[0].map(Math.round), [129, 129, 302, 162]);
  });
}

test("Send to Back and Bring to Front change which mark is on top, each as one undo", async () => {
  const page = await paper(true);
  await draw(page, "rect", [100, 100], [300, 300], { stroke: "#e03131" });
  await draw(page, "rect", [120, 120], [320, 320], { stroke: "#2f9e44" });
  await draw(page, "ellipse", [140, 140], [340, 340], { stroke: "#1971c2" });
  assert.deepEqual(page.names(), ["#e03131", "#2f9e44", "#1971c2"]);
  assert.equal(page.doc.selectedAnnot?.color, "#1971c2");
  assert.deepEqual([page.doc.canRestack("front"), page.doc.canRestack("back")], [false, true]);
  await page.doc.restack("back");
  await page.calm();
  assert.deepEqual(page.names(), ["#1971c2", "#e03131", "#2f9e44"]);
  assert.deepEqual([page.doc.selectedAnnot?.color, page.doc.selectedAnnot?.index], ["#1971c2", 0], "it stays selected");
  assert.deepEqual([page.doc.canRestack("front"), page.doc.canRestack("back")], [true, false]);
  await page.doc.undo();
  await page.calm();
  assert.deepEqual(page.names(), ["#e03131", "#2f9e44", "#1971c2"]);
  page.doc.selectMark("0:0");
  await page.calm();
  await page.doc.restack("front");
  await page.calm();
  assert.deepEqual(page.names(), ["#2f9e44", "#1971c2", "#e03131"]);
  await page.doc.undo();
  await page.calm();
  assert.deepEqual(page.names(), ["#e03131", "#2f9e44", "#1971c2"]);
});

test("a mark that can't be drawn again is never taken apart to change the order", async () => {
  const strange: Mark = { name: "strange", kind: "stamp", rect: [100, 100, 200, 200], color: "#000000", contents: "", op: {} };
  const page = await paper(true, [strange]);
  await draw(page, "rect", [120, 120], [320, 320]);
  assert.equal(page.doc.canRestack("back"), false);
  await page.doc.restack("back");
  assert.equal(page.names()[0], "strange");
});

const annot = (index: number, shape: string, rect: Rect): Annot => ({ id: `0:${index}`, index, page: 0, kind: shape, rects: [rect], color: "#1971c2", contents: "", author: null, modified: null, resolved: false, replies: [], thread: [] });
const style = (shape: string, fill = "", more: Partial<MarkStyle> = {}): MarkStyle => ({ shape, stroke: "#1971c2", fill, width: 2, line: "solid", edges: "sharp", opacity: 1, fontSize: null, strokes: [], ...more });

test("hollow shapes answer on their line, filled ones anywhere inside", () => {
  const box = { x: 100, y: 100, w: 200, h: 100 };
  const middle = { x: 200, y: 150 };
  for (const [kindOf, shape] of [["square", "rect"], ["circle", "ellipse"], ["polygon", "diamond"]] as const) {
    assert.equal(hitOf(annot(0, kindOf, box), middle, 1, style(shape)), null, shape);
    assert.equal(hitOf(annot(0, kindOf, box), middle, 1, style(shape, "#ffc9c9")), "body", shape);
    assert.equal(hitOf(annot(0, kindOf, box), { x: 200, y: 105 }, 1, style(shape)), "edge", shape);
  }
  assert.equal(hitOf(annot(0, "circle", box), { x: 104, y: 104 }, 1, style("ellipse", "#ffc9c9")), null, "outside the curve");
  const line = style("ink", "", { strokes: [[[100, 100], [300, 200]]] });
  assert.equal(hitOf(annot(0, "ink", box), { x: 200, y: 153 }, 1, line), "edge");
  assert.equal(hitOf(annot(0, "ink", box), { x: 280, y: 110 }, 1, line), null);
});

test("what is on top is picked first, and nothing under a filled shape is", () => {
  const list = [annot(0, "freetext", { x: 150, y: 130, w: 60, h: 20 }), annot(1, "square", { x: 100, y: 100, w: 200, h: 100 }), annot(2, "freetext", { x: 220, y: 130, w: 60, h: 20 })];
  const picks = (fill: string, opacity: number, x: number) => annotsAt(list, 0, { x, y: 140 }, 1, undefined, (mark) => (mark.index === 1 ? style("rect", fill, { opacity }) : null)).map((mark) => mark.index);
  assert.deepEqual(picks("#ffc9c9", 1, 170), [1], "covered text isn't seen, so it isn't picked");
  assert.deepEqual(picks("#ffc9c9", 0.5, 170), [0, 1], "text that shows through is");
  assert.deepEqual(picks("", 1, 170), [0]);
  assert.deepEqual(picks("#ffc9c9", 1, 240), [2, 1]);
});
