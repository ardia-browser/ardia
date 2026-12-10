import assert from "node:assert/strict";
import { test } from "node:test";
import { BACKDROP_TAP_SLOP, backdropTapCloses, barCentreShown, SEARCH_ANCHOR_ID, SEARCH_FACE_ID, SEARCH_PLUS_ANCHOR_ID, SEARCH_PLUS_FACE_ID, stageAnchorIds, stageExit } from "./stageBar.ts";

test("a tap on the backdrop closes search, and a drag past the slop does not", () => {
  assert.equal(backdropTapCloses(0), true);
  assert.equal(backdropTapCloses(BACKDROP_TAP_SLOP), true);
  assert.equal(backdropTapCloses(BACKDROP_TAP_SLOP + 1), false);
});

test("a backdrop tap with typed text cancels and folds back into its control", () => {
  assert.equal(stageExit("cancelled", true), "morph");
  assert.equal(stageExit("cancelled", false), "drop");
});

test("each open grows out of, and folds back into, the control that opened it", () => {
  assert.deepEqual(stageAnchorIds("plus"), { anchor: SEARCH_PLUS_ANCHOR_ID, face: SEARCH_PLUS_FACE_ID });
  assert.deepEqual(stageAnchorIds("address"), { anchor: SEARCH_ANCHOR_ID, face: SEARCH_FACE_ID });
});

test("the anchor stays hidden while its panel is up and while it folds back in", () => {
  const bar = { onScreen: true, presented: true, morphs: true };
  assert.equal(barCentreShown(true, "cancelled", { ...bar, presented: false }), true);
  assert.equal(barCentreShown(true, "cancelled", bar), false);
  assert.equal(barCentreShown(false, "cancelled", bar), false);
  assert.equal(barCentreShown(false, "submitted", bar), true);
  assert.equal(barCentreShown(false, "cancelled", { ...bar, onScreen: false }), true);
});
