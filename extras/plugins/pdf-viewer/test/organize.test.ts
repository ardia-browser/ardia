import assert from "node:assert/strict";
import { test } from "node:test";
import * as helpers from "../src/organize.ts";
import type { OrganizeCard } from "../src/organize.ts";

test("parseRangesText parses single pages, inclusive ranges, whitespace, and duplicates", () => {
  assert.deepEqual(helpers.parseRangesText("1-3, 4-6, 7", 7), [
    [0, 1, 2],
    [3, 4, 5],
    [6],
  ]);
  assert.deepEqual(helpers.parseRangesText(" 2 - 4 , 1 , 2 - 2 ", 5), [
    [1, 2, 3],
    [0],
    [1],
  ]);
  assert.deepEqual(helpers.parseRangesText("1-2, 2-3, 1", 4), [
    [0, 1],
    [1, 2],
    [0],
  ]);
  assert.deepEqual(helpers.parseExtractPages("1, 3-5, 3", 6), [0, 2, 3, 4, 2]);
});

test("parseRangesText rejects empty, out-of-range, reversed, and malformed inputs", () => {
  assert.throws(() => helpers.parseRangesText("", 5), /at least one page/i);
  assert.throws(() => helpers.parseRangesText("   ", 5), /at least one page/i);
  assert.throws(() => helpers.parseRangesText("1", 0), /no pages/i);
  assert.throws(() => helpers.parseRangesText("0", 5), /out of range/i);
  assert.throws(() => helpers.parseRangesText("0-2", 5), /out of range/i);
  assert.throws(() => helpers.parseRangesText("6", 5), /out of range/i);
  assert.throws(() => helpers.parseRangesText("3-8", 5), /out of range/i);
  assert.throws(() => helpers.parseRangesText("5-3", 5), /reversed/i);
  assert.throws(() => helpers.parseRangesText("1,,2", 5), /empty/i);
  assert.throws(() => helpers.parseRangesText("1-3,", 5), /empty/i);
  assert.throws(() => helpers.parseRangesText(",1-3", 5), /empty/i);
  assert.throws(() => helpers.parseRangesText("1-2-3", 5), /invalid/i);
  assert.throws(() => helpers.parseRangesText("1-", 5), /invalid/i);
  assert.throws(() => helpers.parseRangesText("-2", 5), /invalid/i);
  assert.throws(() => helpers.parseRangesText("1.5", 5), /invalid/i);
  assert.throws(() => helpers.parseRangesText("abc", 5), /invalid/i);
});

test("buildOrganizeItems normalizes rotations, handles blanks and duplicates, and validates bounds", () => {
  const items = helpers.buildOrganizeItems(
    [
      { page: 2, rotate: 0 },
      { page: null, rotate: 0 },
      { page: 0, rotate: 90 },
      { page: 0, rotate: -90 },
      { page: 1, rotate: 450 },
      { page: null, rotate: 180 },
    ],
    3,
  );
  assert.deepEqual(items, [
    { page: 2 },
    { page: null },
    { page: 0, rotate: 90 },
    { page: 0, rotate: 270 },
    { page: 1, rotate: 90 },
    { page: null, rotate: 180 },
  ]);

  assert.throws(() => helpers.buildOrganizeItems([], 3), /at least one page/i);
  assert.throws(() => helpers.buildOrganizeItems([{ page: -1 }], 3), /invalid page/i);
  assert.throws(() => helpers.buildOrganizeItems([{ page: 3 }], 3), /out of range/i);
  assert.throws(() => helpers.buildOrganizeItems([{ page: 0, rotate: 45 }], 3), /multiple of 90/i);
  assert.throws(() => helpers.buildOrganizeItems([{ page: 1.5 }], 3), /invalid page/i);
});

test("organize card operations handle multi-select move, duplicate, rotate, blank insert, and remove", () => {
  const initial = helpers.createInitialCards(4);
  assert.deepEqual(
    initial.map((c) => c.page),
    [0, 1, 2, 3],
  );

  const movedUp = helpers.moveSelectedCards(initial, new Set(["p-1", "p-3"]), -1);
  assert.deepEqual(
    movedUp.map((c) => c.page),
    [1, 0, 3, 2],
  );

  const clampedUp = helpers.moveSelectedCards(initial, new Set(["p-0", "p-1"]), -1);
  assert.deepEqual(
    clampedUp.map((c) => c.page),
    [0, 1, 2, 3],
  );

  const movedDown = helpers.moveSelectedCards(initial, new Set(["p-0", "p-2"]), 1);
  assert.deepEqual(
    movedDown.map((c) => c.page),
    [1, 0, 3, 2],
  );

  let dupSeq = 1;
  const duplicated = helpers.duplicateSelectedCards(initial, new Set(["p-1"]), () => `dup-${dupSeq++}`);
  assert.deepEqual(
    duplicated.map((c) => [c.id, c.page]),
    [
      ["p-0", 0],
      ["p-1", 1],
      ["dup-1", 1],
      ["p-2", 2],
      ["p-3", 3],
    ],
  );

  const rotated = helpers.rotateSelectedCards(duplicated, new Set(["p-1", "dup-1"]), 90);
  const rotatedTwice = helpers.rotateSelectedCards(rotated, new Set(["dup-1"]), 90);
  assert.deepEqual(
    rotatedTwice.map((c) => c.rotate),
    [0, 90, 180, 0, 0],
  );

  const withBlank = helpers.insertBlankCard(initial, new Set(["p-1"]), "b-1");
  assert.deepEqual(
    withBlank.map((c) => c.page),
    [0, 1, null, 2, 3],
  );

  const appendedBlank = helpers.insertBlankCard(initial, new Set(), "b-2");
  assert.deepEqual(
    appendedBlank.map((c) => c.page),
    [0, 1, 2, 3, null],
  );

  const removed = helpers.removeSelectedCards(initial, new Set(["p-0", "p-2"]));
  assert.deepEqual(
    removed.map((c) => c.page),
    [1, 3],
  );

  const refusedRemoveAll = helpers.removeSelectedCards(initial, new Set(["p-0", "p-1", "p-2", "p-3"]));
  assert.equal(refusedRemoveAll.length, 4);
});

test("previewSplitParts and formatPagesAsRanges cover ranges, every-N, all, and sanitization", () => {
  const byRange = helpers.previewSplitParts("ranges", 7, { ranges: "1-3, 4-6, 7", prefix: "Deck.pdf" });
  assert.equal(byRange.error, null);
  assert.deepEqual(byRange.parts, [
    { index: 1, filename: "Deck-part-1.pdf", pages: [0, 1, 2] },
    { index: 2, filename: "Deck-part-2.pdf", pages: [3, 4, 5] },
    { index: 3, filename: "Deck-part-3.pdf", pages: [6] },
  ]);

  const byEvery = helpers.previewSplitParts("every", 5, { every: 2, prefix: "../bad/name" });
  assert.equal(byEvery.error, null);
  assert.deepEqual(byEvery.parts, [
    { index: 1, filename: "-bad-name-part-1.pdf", pages: [0, 1] },
    { index: 2, filename: "-bad-name-part-2.pdf", pages: [2, 3] },
    { index: 3, filename: "-bad-name-part-3.pdf", pages: [4] },
  ]);

  const byAll = helpers.previewSplitParts("all", 3, { prefix: "   " });
  assert.equal(byAll.error, null);
  assert.deepEqual(byAll.parts, [
    { index: 1, filename: "split-part-1.pdf", pages: [0] },
    { index: 2, filename: "split-part-2.pdf", pages: [1] },
    { index: 3, filename: "split-part-3.pdf", pages: [2] },
  ]);

  const badEvery = helpers.previewSplitParts("every", 5, { every: 0 });
  assert.ok(badEvery.error);
  assert.equal(badEvery.parts.length, 0);

  const badRange = helpers.previewSplitParts("ranges", 5, { ranges: "4-2" });
  assert.ok(badRange.error);
  assert.equal(badRange.parts.length, 0);

  assert.equal(helpers.formatPagesAsRanges([0, 2, 3, 4, 2, 6]), "1, 3-5, 7");
  assert.equal(helpers.formatPagesAsRanges([]), "");
  assert.equal(helpers.sanitizeSplitPrefix("..."), "split");
});

const four = (): OrganizeCard[] => [0, 1, 2, 3, 4, 5].map((page) => ({ id: `p-${page}`, page, rotate: 0 }) as OrganizeCard);
const ids = four().map((card) => card.id);

test("a click picks one tile, Command toggles and Shift picks the range from the last one", () => {
  const plain = { shift: false, toggle: false };
  let now: { selected: string[]; anchor: string | null } = helpers.clickSelection(ids, [], null, "p-1", plain);
  assert.deepEqual(now, { selected: ["p-1"], anchor: "p-1" });
  now = helpers.clickSelection(ids, now.selected, now.anchor, "p-4", { shift: true, toggle: false });
  assert.deepEqual(now, { selected: ["p-1", "p-2", "p-3", "p-4"], anchor: "p-1" });
  now = helpers.clickSelection(ids, now.selected, now.anchor, "p-0", { shift: true, toggle: false });
  assert.deepEqual(now, { selected: ["p-0", "p-1"], anchor: "p-1" }, "the anchor stays, so the range can turn round");
  now = helpers.clickSelection(ids, now.selected, now.anchor, "p-5", { shift: false, toggle: true });
  assert.deepEqual(now.selected, ["p-0", "p-1", "p-5"]);
  now = helpers.clickSelection(ids, now.selected, now.anchor, "p-0", { shift: false, toggle: true });
  assert.deepEqual(now.selected, ["p-1", "p-5"]);
  assert.deepEqual(helpers.clickSelection(ids, ["p-2"], "p-2", "p-2", plain), { selected: [], anchor: null });
  assert.deepEqual(helpers.clickSelection(ids, [], "gone", "p-3", { shift: true, toggle: false }).selected, ["p-3"], "a removed anchor counts as none");
});

test("dropping a block keeps its order, every page, and lands at the bar", () => {
  const order = (chosen: string[], slot: number) => helpers.dropCards(four(), new Set(chosen), slot).map((card) => card.page);
  assert.deepEqual(order(["p-0"], 3), [1, 2, 0, 3, 4, 5]);
  assert.deepEqual(order(["p-4", "p-1"], 0), [1, 4, 0, 2, 3, 5]);
  assert.deepEqual(order(["p-1", "p-3"], 6), [0, 2, 4, 5, 1, 3]);
  for (let mask = 0; mask < 64; mask++) {
    const chosen = ids.filter((_, at) => mask & (1 << at));
    for (let slot = 0; slot <= 6; slot++) assert.deepEqual([...order(chosen, slot)].sort(), [0, 1, 2, 3, 4, 5]);
  }
  assert.deepEqual(order(["p-2"], 2), [0, 1, 2, 3, 4, 5], "dropping it where it was changes nothing");
  assert.deepEqual(order(["p-2"], 3), [0, 1, 2, 3, 4, 5]);
});

test("the pointer finds the tile under it and the gap beside it", () => {
  const cell = { w: 100, h: 150 };
  assert.equal(helpers.cellAt({ x: 250, y: 160 }, 4, cell, 10), 6);
  assert.equal(helpers.cellAt({ x: 250, y: 310 }, 4, cell, 10), -1, "empty space after the last page");
  assert.equal(helpers.cellAt({ x: -5, y: 10 }, 4, cell, 10), -1);
  assert.equal(helpers.slotAt({ x: 140, y: 20 }, 4, cell, 10), 1);
  assert.equal(helpers.slotAt({ x: 160, y: 20 }, 4, cell, 10), 2);
  assert.equal(helpers.slotAt({ x: 390, y: 20 }, 4, cell, 10), 4);
  assert.equal(helpers.slotAt({ x: 390, y: 9999 }, 4, cell, 10), 10);
  assert.equal(helpers.slotAt({ x: -90, y: -90 }, 4, cell, 10), 0);
});

test("cutting and joining parts writes ranges that read back the same", () => {
  let groups = [[0, 1, 2, 3, 4, 5]];
  const parts = () => groups.map((pages) => ({ pages }));
  groups = helpers.cutParts(parts(), 0, 1);
  groups = helpers.cutParts(parts(), 1, 4);
  assert.deepEqual(groups, [[0, 1], [2, 3, 4], [5]]);
  assert.equal(helpers.rangesOf(groups), "1-2, 3-5, 6");
  assert.deepEqual(helpers.parseRangesText(helpers.rangesOf(groups), 6), groups);
  assert.deepEqual(helpers.joinParts(parts(), 0), [[0, 1, 2, 3, 4], [5]]);
  assert.deepEqual(helpers.cutParts(parts(), 0, 1), groups, "the last page of a part has nothing after it to cut");
  assert.equal(helpers.joinsNext([{ pages: [0] }, { pages: [2] }], 0), false);
  assert.deepEqual(helpers.joinParts([{ pages: [0] }, { pages: [2] }], 0), [[0], [2]], "parts with a page missing between them can't join");
});

test("the split preview draws only the rows near the view and keeps its height", () => {
  const parts = Array.from({ length: 900 }, (_, part) => ({ pages: [part * 3, part * 3 + 1, part * 3 + 2] }));
  const rows = helpers.splitRows(parts, 2, 122);
  const total = rows.reduce((sum, row) => sum + row.height, 0);
  assert.equal(rows.filter((row) => row.kind === "pages").length, 1800);
  for (const top of [0, 5000, 120000, total]) {
    const seen = helpers.rowWindow(rows, top, 500);
    const shown = rows.slice(seen.from, seen.to).reduce((sum, row) => sum + row.height, 0);
    assert.equal(seen.before + shown + seen.after, total, `${top}`);
    assert.ok(seen.to - seen.from < 30 && seen.before <= top);
  }
});
