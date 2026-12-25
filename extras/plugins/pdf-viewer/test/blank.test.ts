import { test } from "node:test";
import assert from "node:assert/strict";

import { BlankPdfs, paperFor } from "../src/blank.ts";
import { pageGaps, thumbGaps } from "../src/gaps.ts";
import { computeLayout, pageRect } from "../src/layout.ts";
import { THUMB_FRAME, thumbHeight, thumbStack } from "../src/thumbs.ts";

const LETTER = { w: 612, h: 792 };

test("a new PDF gets a folder of its own, and one that was cleaned up comes back", async () => {
  const files = new Set<string>();
  const made: string[][] = [];
  const blanks = new BlankPdfs({
    storageDir: () => "/data/pdf",
    exists: async (path) => files.has(path),
    mkdir: async () => {},
    create: async (path, pageSize) => {
      files.add(path);
      made.push([path, pageSize]);
    },
    westOfGreenwich: (month) => (month === 6 ? 180 : 240),
  });
  const path = await blanks.start("k1");
  assert.equal(path, "/data/pdf/documents/new-k1/Untitled.pdf");
  await blanks.prepare(path);
  assert.equal(made.length, 1, "an existing file is left alone");
  files.clear();
  await Promise.all([blanks.prepare(path), blanks.prepare(path)]);
  assert.deepEqual(made, [[path, "letter"], [path, "letter"]]);
  assert.ok(blanks.owns(path));
  for (const other of ["/Users/me/Untitled.pdf", "/data/pdf/documents/abc-1.pdf", "/data/pdf/documents/new-k1/../../x/Untitled.pdf"]) assert.equal(blanks.owns(other), false, other);
});

test("the Americas get Letter and everyone else A4", () => {
  assert.deepEqual([300, 480, 600].map(paperFor), ["letter", "letter", "letter"]);
  assert.deepEqual([0, -60, -330, 180, -600].map(paperFor), ["a4", "a4", "a4", "a4", "a4"]);
});

test("gaps between pages side by side stand upright and follow the reading direction", () => {
  const sizes = [LETTER, LETTER, LETTER, LETTER];
  for (const r2l of [false, true]) {
    const layout = computeLayout(sizes, 0.5, [900, 700], 2, { perRow: 2, cover: false, r2l });
    const gaps = pageGaps(layout, 0, 4);
    assert.deepEqual(gaps.map((gap) => gap.at), [0, 1, 2, 3, 4]);
    assert.ok(gaps.every((gap) => gap.upright && gap.zone.h > gap.zone.w));
    const [first, second] = [pageRect(layout, 0), pageRect(layout, 1)];
    const middle = gaps[1].zone.x + gaps[1].zone.w / 2;
    assert.ok(middle > Math.min(first.x, second.x) && middle < Math.max(first.x, second.x));
  }
});

test("the sidebar's gaps sit between one page's number and the next page, touching neither", () => {
  const sizes = [LETTER, { w: 792, h: 612 }, LETTER];
  const stack = thumbStack(sizes);
  for (const from of [0, 1]) {
    const gaps = thumbGaps(stack, from, 3);
    assert.deepEqual(gaps.map((gap) => gap.at), [0, 1, 2, 3].slice(from));
    for (const { at, zone } of gaps) {
      const next = stack.tops[at] - stack.tops[from];
      assert.equal(zone.y + zone.h, next);
      if (at > from) assert.ok(zone.y >= stack.tops[at - 1] - stack.tops[from] + thumbHeight(sizes[at - 1]) + THUMB_FRAME);
    }
  }
});
