import assert from "node:assert/strict";
import { test } from "node:test";
import { BACKDROP_TAP_SLOP, backdropTapCloses, barCentreShown, SEARCH_ANCHOR_ID, SEARCH_FACE_ID, SEARCH_PLUS_ANCHOR_ID, SEARCH_PLUS_FACE_ID, SEARCH_START_PLUS_ANCHOR_ID, SEARCH_START_PLUS_FACE_ID, stageAnchorIds, stageExit, START_PLUS_MORPH_IDS, DECK_PLUS_MORPH_IDS, stageLeadMaterial } from "./stageBar.ts";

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
  assert.deepEqual(stageAnchorIds("startPlus"), { anchor: SEARCH_START_PLUS_ANCHOR_ID, face: SEARCH_START_PLUS_FACE_ID });
});

test("the start page + carries its own ids, so it never collides with the page bar's +", () => {
  assert.deepEqual(START_PLUS_MORPH_IDS, stageAnchorIds("startPlus"));
  assert.notEqual(START_PLUS_MORPH_IDS.anchor, stageAnchorIds("plus").anchor);
});

test("the deck + carries its own ids, so it never collides with the page bar's or the start page's +", () => {
  assert.deepEqual(DECK_PLUS_MORPH_IDS, stageAnchorIds("deckPlus"));
  const anchors = new Set((["address", "plus", "startPlus", "deckPlus"] as const).map((from) => stageAnchorIds(from).anchor));
  assert.equal(anchors.size, 4);
});

test("the anchor stays hidden while its panel is up and while it folds back in", () => {
  const bar = { onScreen: true, presented: true, morphs: true };
  assert.equal(barCentreShown(true, "cancelled", { ...bar, presented: false }), true);
  assert.equal(barCentreShown(true, "cancelled", bar), false);
  assert.equal(barCentreShown(false, "cancelled", bar), false);
  assert.equal(barCentreShown(false, "submitted", bar), true);
  assert.equal(barCentreShown(false, "cancelled", { ...bar, onScreen: false }), true);
});

test("the travelling shape is glass whenever the field it lands in is system glass, so the handoff never switches material", () => {
  assert.equal(stageLeadMaterial(false, true, "frost"), "glass");
  assert.equal(stageLeadMaterial(false, false, "frost"), "frost");
  assert.equal(stageLeadMaterial(true, true, "frost"), "solid");
});
