import { test } from "node:test";
import assert from "node:assert/strict";
import { dragKind, dropKind, extensionOf, insertionAt, insertionBar, insertionLabel, sortDrops } from "../src/drops.ts";
import { computeLayout, pageRect } from "../src/layout.ts";
import type { Arrange } from "../src/layout.ts";
import { annotAt, annotsAt, canHoldNote, canMove, canRecolor, canResize, hasNote, shiftedId, withoutAnnots } from "../src/marks.ts";
import { CARD_GAP, CARD_WIDTH, MARKER, NEW_NOTE, POPOVER_WIDTH, noteBoard, noteHeight, noteLines, markerRect, placeBeside, placeUnder, spreadMarkers, stackCards, wrappedLines } from "../src/notes.ts";
import type { BoardInput } from "../src/notes.ts";
import { follow, inverseOrder, orderAfterDelete, orderAfterInsert } from "../src/pages.ts";
import type { Annot } from "../src/types.ts";

const LETTER = { w: 612, h: 792 };

function annot(index: number, kind: string, rects: Annot["rects"], extra: Partial<Annot> = {}): Annot {
  const page = extra.page ?? 0;
  return { id: `${page}:${index}`, index, kind, page, rects, color: "#ffd400", contents: "", author: null, modified: null, resolved: false, replies: [], thread: [], ...extra };
}

function pages(count: number) {
  return Array.from({ length: count }, () => LETTER);
}

test("a click picks the smallest mark under it, never a link, and thin strokes are easy to hit", () => {
  const list = [
    annot(0, "square", [{ x: 50, y: 50, w: 300, h: 300 }]),
    annot(1, "highlight", [{ x: 100, y: 100, w: 200, h: 14 }, { x: 60, y: 116, w: 120, h: 14 }]),
    annot(2, "note", [{ x: 290, y: 98, w: 20, h: 20 }]),
    annot(3, "line", [{ x: 400, y: 200, w: 100, h: 1 }]),
    annot(4, "link", [{ x: 100, y: 100, w: 20, h: 14 }]),
  ];
  assert.equal(annotAt(list, 0, { x: 110, y: 105 }, 1)?.index, 1);
  assert.equal(annotAt(list, 0, { x: 200, y: 125 }, 1)?.index, 0, "beside the highlight's short last line");
  assert.equal(annotAt(list, 0, { x: 295, y: 105 }, 1)?.index, 2);
  assert.equal(annotAt(list, 0, { x: 450, y: 205 }, 1)?.index, 3);
  assert.equal(annotAt(list, 0, { x: 450, y: 215 }, 1), null);
  assert.equal(annotAt(list, 1, { x: 110, y: 105 }, 1), null);
});

test("each kind of mark offers only what works on it", () => {
  const offers = (kind: string) => [canMove(kind), canResize(kind), canRecolor(kind), canHoldNote(kind)];
  assert.deepEqual(offers("highlight"), [false, false, true, true]);
  assert.deepEqual(offers("ink"), [true, true, true, true]);
  assert.deepEqual(offers("note"), [false, false, true, true]);
  assert.deepEqual(offers("signature"), [true, true, false, false]);
  assert.deepEqual(offers("image"), [true, true, false, false]);
  assert.deepEqual(offers("redact"), [false, false, false, false]);
  assert.equal(hasNote(annot(0, "highlight", [])), false);
  assert.equal(hasNote(annot(0, "highlight", [], { contents: "why" })), true);
  assert.equal(hasNote(annot(0, "freetext", [], { contents: "words on the page" })), false);
});

test("deleting a mark renumbers the ones after it on that page only", () => {
  const list = [annot(0, "note", []), annot(1, "ink", []), annot(2, "note", []), annot(2, "note", [], { page: 1 })];
  assert.deepEqual(withoutAnnots(list, 0, [1]).map((entry) => entry.id), ["0:0", "0:1", "1:2"]);
  assert.equal(shiftedId("0:2", 0, [1]), "0:1");
  assert.equal(shiftedId("0:1", 0, [1]), null);
  assert.equal(shiftedId("0:0", 0, [1]), "0:0");
  assert.equal(shiftedId("1:2", 0, [1]), "1:2");
});

test("page orders undo exactly and keep the reader on the same page", () => {
  const removed = orderAfterDelete(5, [1, 2]);
  assert.deepEqual(removed, [0, 3, 4]);
  assert.deepEqual(inverseOrder(removed, 5), [0, null, null, 1, 2]);
  assert.deepEqual(orderAfterInsert(3, 1, 2), [0, null, null, 1, 2]);
  assert.deepEqual(inverseOrder(orderAfterInsert(3, 1, 2), 3), [0, 3, 4]);
  assert.equal(follow(removed, 3), 1);
  assert.equal(follow(removed, 2), 1, "a deleted page hands over to the one after it");
  assert.equal(follow([2, 1], 0), 0);
});

test("dropped files are sorted by what can be done with them", () => {
  assert.equal(extensionOf("/x/My Photo.HEIC"), "heic");
  assert.equal(extensionOf("C:\\x\\scan.tiff"), "tiff");
  assert.equal(extensionOf("/x/.pdf"), "");
  for (const name of ["png", "jpg", "jpeg", "webp", "gif", "tiff", "heic"]) assert.equal(dropKind(name), "image", name);
  assert.equal(dragKind(["", "pdf"]), "pdf");
  assert.equal(dragKind(["docx", "png", "pdf"]), "image");
  assert.deepEqual(sortDrops(["/a.png", "/b.pdf", "/c.docx"]), { images: ["/a.png"], pdfs: ["/b.pdf"], others: ["/c.docx"] });
});

test("a dropped PDF goes in at the nearest gap between pages, in rows and right to left too", () => {
  const at = (arrange: Arrange, page: number, fx: number, fy: number) => {
    const layout = computeLayout(pages(8), 0.5, [1400, 900], 2, arrange);
    const rect = pageRect(layout, page);
    return insertionAt(layout, { x: rect.x + rect.w * fx, y: rect.y + rect.h * fy });
  };
  const single = { perRow: 1, cover: false, r2l: false };
  assert.equal(at(single, 2, 0.5, 0.1), 2);
  assert.equal(at(single, 2, 0.5, 0.9), 3);
  assert.equal(at({ ...single, perRow: 4 }, 5, 0.1, 0.9), 5);
  assert.equal(at({ ...single, perRow: 4 }, 5, 0.9, 0.1), 6);
  assert.equal(at({ perRow: 2, cover: false, r2l: true }, 2, 0.9, 0.5), 2);
  assert.equal(at({ perRow: 2, cover: false, r2l: true }, 2, 0.1, 0.5), 3);
  assert.equal(insertionLabel(0, 8), "Before page 1");
  assert.equal(insertionLabel(8, 8), "After page 8");
  assert.equal(insertionLabel(3, 8), "Between pages 3 and 4");
  const layout = computeLayout(pages(3), 1, [900, 700], 2, single);
  const bar = insertionBar(layout, 1);
  assert.ok(bar && bar.y > pageRect(layout, 0).y + pageRect(layout, 0).h && bar.y + bar.h < pageRect(layout, 1).y);
});

test("stacked cards never overlap and the active one stays at its pin", () => {
  const slots = Array.from({ length: 9 }, (_, i) => ({ id: `n${i}`, y: 100 + (i % 4) * 12, h: 40 + i * 9 }));
  for (const active of [null, ...slots.map((slot) => slot.id)]) {
    const placed = stackCards(slots, active);
    assert.equal(placed.size, slots.length);
    const rows = slots.map((slot) => ({ top: placed.get(slot.id)!, bottom: placed.get(slot.id)! + slot.h })).sort((a, b) => a.top - b.top);
    for (let i = 1; i < rows.length; i++) assert.ok(rows[i].top >= rows[i - 1].bottom + CARD_GAP - 1e-6, `${active}`);
    if (active) assert.equal(placed.get(active), slots.find((slot) => slot.id === active)!.y);
  }
  assert.equal(stackCards([], "gone").size, 0);
});

test("a note popover stays in view wherever its pin is", () => {
  for (const view of [{ x: 0, y: 0, w: 1200, h: 800 }, { x: 40, y: 900, w: 420, h: 500 }, { x: 0, y: 0, w: 320, h: 300 }]) {
    for (let x = view.x; x <= view.x + view.w; x += 35) {
      for (let y = view.y; y <= view.y + view.h; y += 35) {
        const size = { w: 300, h: 220 };
        const at = placeBeside({ x, y, w: 20, h: 20 }, size, view);
        assert.ok(at.x >= view.x + 8 - 1e-6 && at.y >= view.y + 8 - 1e-6, `${x},${y}`);
        assert.ok(at.x + size.w <= Math.max(view.x + view.w, view.x + 8 + size.w) && at.y + size.h <= view.y + view.h, `${x},${y}`);
        const covers = at.x < x + 20 && at.x + size.w > x && at.y < y + 20 && at.y + size.h > y;
        if (view.w > 2 * size.w + 60) assert.equal(covers, false, "the pin stays visible");
      }
    }
  }
});

test("notes sit in the margin when it has room and in a popover in every other layout", () => {
  const notes = [annot(0, "note", [{ x: 200, y: 100, w: 20, h: 20 }], { contents: "first" }), annot(1, "note", [{ x: 210, y: 110, w: 20, h: 20 }], { contents: "second" }), annot(2, "highlight", [{ x: 80, y: 300, w: 100, h: 12 }])];
  const board = (width: number, arrange: Arrange, zoom: number, extra: Partial<BoardInput> = {}) => {
    const layout = computeLayout(pages(9), zoom, [width, 800], 2, arrange);
    return noteBoard({ layout, annots: notes, washed: () => false, range: [0, 1], scroll: { x: 0, y: -60 }, viewport: { width, height: 800 }, covered: 0, focused: null, draft: null, ...extra });
  };
  const single = { perRow: 1, cover: false, r2l: false };
  const wide = board(1400, single, 1.4);
  assert.equal(wide.margin, true);
  assert.deepEqual(wide.cards.map((card) => card.id), ["0:0", "0:1"], "a highlight without a note has no card");
  assert.ok(wide.cards.every((card) => card.x + CARD_WIDTH <= 1400));
  const open = board(1400, single, 1.4, { focused: "0:1" });
  assert.equal(open.cards.find((card) => card.id === "0:1")?.state, "open");
  for (const [width, arrange, zoom] of [[800, single, 1.25], [1400, { ...single, perRow: 2 }, 0.9], [1400, { ...single, perRow: 4 }, 1], [1400, { ...single, perRow: 8, r2l: true }, 1]] as const) {
    assert.equal(board(width, arrange, zoom).cards.length, 0, "quiet notes are only pins");
    for (const covered of [0, 280]) {
      const { margin, cards } = board(width, arrange, zoom, { focused: "0:0", covered });
      assert.equal(margin, false);
      assert.equal(cards.length, 1);
      assert.ok(cards[0].x >= covered + 8 && cards[0].x + cards[0].w <= width, `${width} ${arrange.perRow} ${covered}`);
      assert.ok(cards[0].w <= POPOVER_WIDTH && cards[0].y >= -60 + 58);
    }
  }
  const draft = { kind: "note" as const, page: 0, at: { x: 580, y: 700 }, text: "", annotId: null, rects: [] };
  const fresh = board(1400, single, 1.4, { draft });
  assert.equal(fresh.cards.find((card) => card.id === NEW_NOTE)?.state, "editing");
});

test("a card is measured for the text it shows", () => {
  assert.equal(wrappedLines("one\ntwo\n", 200, 12), 3);
  assert.equal(wrappedLines("word ".repeat(20).trim(), 100, 12) > 3, true);
  assert.equal(wrappedLines("x".repeat(400), 100, 12) >= 20, true);
  assert.equal(wrappedLines("注".repeat(20), 120, 12), 2);
  const long = "sentence with words ".repeat(40);
  assert.equal(noteLines(long, "quiet"), 3);
  assert.ok(noteHeight(long, "open") > noteHeight(long, "quiet"));
  assert.ok(noteHeight(long, "editing") >= noteHeight("", "editing"));
});

test("deleting several marks at once renumbers what is left and its replies", () => {
  const list = [annot(0, "ink", []), annot(1, "note", [], { replies: [2, 4] }), annot(3, "line", []), annot(5, "note", [])];
  assert.deepEqual(withoutAnnots(list, 0, [0, 2, 3]).map((entry) => [entry.id, entry.replies]), [["0:0", [1]], ["0:2", []]]);
  assert.equal(shiftedId("0:5", 0, [0, 2, 3]), "0:2");
});

test("marks on top of each other are all under the pointer, smallest first", () => {
  const list = [annot(0, "square", [{ x: 0, y: 0, w: 300, h: 300 }]), annot(1, "ink", [{ x: 10, y: 10, w: 50, h: 50 }]), annot(2, "circle", [{ x: 0, y: 0, w: 100, h: 100 }])];
  assert.deepEqual(annotsAt(list, 0, { x: 20, y: 20 }, 1).map((entry) => entry.index), [1, 2, 0]);
});

test("margin markers stay at the page's edge and never sit on each other", () => {
  const rects = [100, 104, 90, 400].map((y) => markerRect(LETTER, y));
  assert.ok(rects.every((rect) => rect.x + rect.w <= LETTER.w && rect.w === MARKER));
  const spread = spreadMarkers(rects);
  const tops = spread.map((rect) => rect.y).sort((a, b) => a - b);
  for (let i = 1; i < tops.length; i++) assert.ok(tops[i] >= tops[i - 1] + MARKER);
  assert.equal(spread[3].y, rects[3].y, "a marker with room doesn't move");
});

test("a note on words opens under them and a resolved one leaves the page", () => {
  const view = { x: 0, y: 0, w: 900, h: 700 };
  const words = { x: 200, y: 300, w: 180, h: 14 };
  const under = placeUnder(words, { w: 300, h: 160 }, view);
  assert.ok(under.y >= words.y + words.h, "the words stay readable");
  const above = placeUnder({ ...words, y: 640 }, { w: 300, h: 160 }, view);
  assert.ok(above.y + 160 <= 640);
  const layout = computeLayout(pages(1), 1.4, [1400, 800], 2, { perRow: 1, cover: false, r2l: false });
  const list = [annot(0, "highlight", [words], { contents: "kept" }), annot(1, "highlight", [{ ...words, y: 340 }], { contents: "done", resolved: true })];
  const board = (focused: string | null) => noteBoard({ layout, annots: list, washed: () => true, range: [0, 1], scroll: { x: 0, y: 0 }, viewport: { width: 1400, height: 800 }, covered: 0, focused, draft: null }).cards.map((card) => card.id);
  assert.deepEqual(board(null), ["0:0"]);
  assert.deepEqual(board("0:1"), ["0:0", "0:1"], "opening it from the sidebar shows it");
});
