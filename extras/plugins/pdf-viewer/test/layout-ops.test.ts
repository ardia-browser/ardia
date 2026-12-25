import { test } from "node:test";
import assert from "node:assert/strict";
import * as compareMod from "../src/compare.ts";
import * as layoutMod from "../src/layout-ops.ts";

test("formatPageNumberPreview expands presets and template tokens", () => {
  assert.equal(layoutMod.formatPageNumberPreview("1", 1, 0, 12), "1");
  assert.equal(layoutMod.formatPageNumberPreview("1 / N", 1, 2, 12), "3 / 12");
  assert.equal(layoutMod.formatPageNumberPreview("Page 1 of N", 5, 1, 10), "Page 6 of 10");
  assert.equal(layoutMod.formatPageNumberPreview("BATES-{n} ({page}/{total})", 100, 3, 20), "BATES-103 (4/20)");
  assert.equal(layoutMod.formatPageNumberPreview("", 1, 0, 5), "1");
});

test("parsePageRangeInput parses single pages, ranges, reverse ranges and clamps to document", () => {
  assert.deepEqual(layoutMod.parsePageRangeInput("1-3, 5, 8-10", 10), [0, 1, 2, 4, 7, 8, 9]);
  assert.deepEqual(layoutMod.parsePageRangeInput("5-3, 2, 2, 99, 0", 6), [1, 2, 3, 4]);
  assert.deepEqual(layoutMod.parsePageRangeInput("", 10), []);
  assert.deepEqual(layoutMod.parsePageRangeInput("1-3", 0), []);
});

test("rotateTargetPages resolves all, current, odd, even and custom ranges", () => {
  assert.deepEqual(layoutMod.rotateTargetPages("all", 2, 4), [0, 1, 2, 3]);
  assert.deepEqual(layoutMod.rotateTargetPages("current", 2, 4), [2]);
  assert.deepEqual(layoutMod.rotateTargetPages("odd", 0, 5), [0, 2, 4]);
  assert.deepEqual(layoutMod.rotateTargetPages("even", 0, 5), [1, 3]);
  assert.deepEqual(layoutMod.rotateTargetPages("range", 0, 6, "2-4, 6"), [1, 2, 3, 5]);
  assert.deepEqual(layoutMod.rotateTargetPages("all", 0, 0), []);
});

test("computeCropPreview handles points, percentages and clamps remaining dimensions to at least 36pt", () => {
  const pt = layoutMod.computeCropPreview({ w: 612, h: 792 }, { top: 36, right: 18, bottom: 36, left: 18 }, "pt");
  assert.deepEqual(pt, { x0: 18, y0: 36, x1: 594, y1: 756, width: 576, height: 720, clamped: false });

  const pct = layoutMod.computeCropPreview({ w: 600, h: 800 }, { top: 10, right: 10, bottom: 10, left: 10 }, "percent");
  assert.deepEqual(pct, { x0: 60, y0: 80, x1: 540, y1: 720, width: 480, height: 640, clamped: false });

  const clamped = layoutMod.computeCropPreview({ w: 612, h: 792 }, { top: 500, right: 400, bottom: 500, left: 400 }, "pt");
  assert.equal(clamped.clamped, true);
  assert.equal(clamped.width, 36);
  assert.equal(clamped.height, 36);
  assert.ok(clamped.x1 > clamped.x0 && clamped.y1 > clamped.y0);
});

test("LayoutModal request builders construct valid RPC payloads", () => {
  const base = layoutMod.initialLayoutModalState();
  const numReq = layoutMod.buildPageNumberRequest({ ...base, numberScope: "current", numberStart: "4" }, 2, 10);
  assert.deepEqual(numReq.pages, [2]);
  assert.equal(numReq.startNumber, 4);
  assert.equal(numReq.position, "bottom-center");

  const wmText = layoutMod.buildWatermarkRequest({ ...base, watermarkText: "  DRAFT  ", watermarkPosition: "tile" }, 0, 5);
  assert.ok(wmText);
  assert.equal(wmText.text, "DRAFT");
  assert.equal(wmText.position, "tile");
  assert.equal(layoutMod.buildWatermarkRequest({ ...base, watermarkText: "   " }, 0, 5), null);

  const wmImg = layoutMod.buildWatermarkRequest({ ...base, watermarkMode: "image", watermarkImagePath: "/tmp/logo.png" }, 1, 5);
  assert.ok(wmImg);
  assert.equal(wmImg.imagePath, "/tmp/logo.png");

  const cropReq = layoutMod.buildCropRequest({ ...base, cropTop: "18", cropRight: "18", cropBottom: "18", cropLeft: "18", cropScope: "current" }, 3, 5);
  assert.deepEqual(cropReq, { top: 18, right: 18, bottom: 18, left: 18, unit: "pt", pages: [3] });

  const rotReq = layoutMod.buildRotateRequest({ ...base, rotateScope: "odd", rotateDegrees: -90 }, 0, 4);
  assert.deepEqual(rotReq, { pages: [0, 2], degrees: -90 });
});

test("summarizeCompareResult aggregates changed pages and text diffs", () => {
  const identical = compareMod.summarizeCompareResult({
    otherName: "v2.pdf",
    pageCountA: 3,
    pageCountB: 3,
    changedPages: [],
    pages: [
      { page: 0, hasDiff: false, textChanges: [], addedCount: 0, removedCount: 0, visualDiffRatio: 0, imageA: null, imageB: null, imageDiff: null },
    ],
  });
  assert.equal(identical.identical, true);
  assert.equal(identical.badgeText, "Identical documents");

  const changed = compareMod.summarizeCompareResult({
    otherName: "v2.pdf",
    pageCountA: 3,
    pageCountB: 4,
    changedPages: [0, 2],
    pages: [
      { page: 0, hasDiff: true, textChanges: [{ kind: "insert", textB: "New" }], addedCount: 3, removedCount: 1, visualDiffRatio: 0.04, imageA: "/tmp/a.bmp", imageB: "/tmp/b.bmp", imageDiff: "/tmp/d.bmp" },
      { page: 1, hasDiff: false, textChanges: [], addedCount: 0, removedCount: 0, visualDiffRatio: 0, imageA: null, imageB: null, imageDiff: null },
      { page: 2, hasDiff: true, textChanges: [{ kind: "delete", textA: "Old" }], addedCount: 2, removedCount: 4, visualDiffRatio: 0.12, imageA: "/tmp/a2.bmp", imageB: "/tmp/b2.bmp", imageDiff: "/tmp/d2.bmp" },
    ],
  });
  assert.equal(changed.identical, false);
  assert.equal(changed.changedPagesCount, 2);
  assert.equal(changed.addedCount, 5);
  assert.equal(changed.removedCount, 5);
  assert.equal(changed.badgeText, "2 pages changed · +5 / -5 text diffs");
});

test("CompareView navigation, filtering and formatting helpers handle edge cases", () => {
  assert.equal(compareMod.nextChangedPageIndex([1, 4, 7], 0, 1), 1);
  assert.equal(compareMod.nextChangedPageIndex([1, 4, 7], 4, 1), 7);
  assert.equal(compareMod.nextChangedPageIndex([1, 4, 7], 7, 1), 1);
  assert.equal(compareMod.nextChangedPageIndex([1, 4, 7], 4, -1), 1);
  assert.equal(compareMod.nextChangedPageIndex([1, 4, 7], 1, -1), 7);
  assert.equal(compareMod.nextChangedPageIndex([], 0, 1), null);

  const changes = [
    { kind: "insert", textB: "a" },
    { kind: "delete", textA: "b" },
    { kind: "change", textA: "c", textB: "d" },
  ];
  assert.equal(compareMod.filterCompareChanges(changes, "all").length, 3);
  assert.equal(compareMod.filterCompareChanges(changes, "insert").length, 1);
  assert.equal(compareMod.filterCompareChanges(changes, "delete").length, 1);
  assert.equal(compareMod.filterCompareChanges(changes, "change").length, 1);

  assert.equal(compareMod.formatDiffRatio(0), "0%");
  assert.equal(compareMod.formatDiffRatio(0.0004), "<0.1%");
  assert.equal(compareMod.formatDiffRatio(0.0345), "3.5%");

  assert.equal(compareMod.comparePageLabel({ page: 2, pageA: 2, pageB: 2, hasDiff: true, textChanges: [], addedCount: 0, removedCount: 0, visualDiffRatio: 0, imageA: null, imageB: null, imageDiff: null }), "Page 3");
  assert.equal(compareMod.comparePageLabel({ page: 2, pageA: 1, pageB: 2, hasDiff: true, textChanges: [], addedCount: 0, removedCount: 0, visualDiffRatio: 0, imageA: null, imageB: null, imageDiff: null }), "A:2 · B:3");
  assert.equal(compareMod.comparePageLabel({ page: 2, pageA: null, pageB: 2, hasDiff: true, textChanges: [], addedCount: 0, removedCount: 0, visualDiffRatio: 0, imageA: null, imageB: null, imageDiff: null }), "Added page B:3");
  assert.equal(compareMod.comparePageLabel({ page: 2, pageA: 2, pageB: null, hasDiff: true, textChanges: [], addedCount: 0, removedCount: 0, visualDiffRatio: 0, imageA: null, imageB: null, imageDiff: null }), "Removed page A:3");
});
