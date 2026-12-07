import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { spaceAimedAt, spaceNeighbourShown, spacePageOffset, spacePageTarget, spaceShiftAfterEntering } from "./spacePaging.ts";

describe("paging between Spaces", () => {
  it("follows the finger one to one while there is a Space to go to", () => {
    assert.equal(spacePageOffset(-120, 0, 3, 400), -120);
    assert.equal(spacePageOffset(80, 1, 3, 400), 80);
    assert.equal(spacePageOffset(-900, 1, 3, 400), -400);
  });

  it("resists past the first and last Space and never travels far", () => {
    const pulled = spacePageOffset(200, 0, 3, 400);
    assert.ok(pulled > 0 && pulled < 200 * 0.55);
    assert.ok(spacePageOffset(5000, 0, 3, 400) < 400 * 0.18 + 1e-9);
    assert.ok(spacePageOffset(-200, 2, 3, 400) < 0);
  });

  it("picks the next Space past half a page or on a flick, and stays at the ends", () => {
    assert.equal(spacePageTarget(-210, 0, 0, 3, 400), 1);
    assert.equal(spacePageTarget(-100, 0, 0, 3, 400), 0);
    assert.equal(spacePageTarget(-60, -900, 0, 3, 400), 1);
    assert.equal(spacePageTarget(120, 900, 1, 3, 400), 0);
    assert.equal(spacePageTarget(-150, 1200, 1, 3, 400), 1);
    assert.equal(spacePageTarget(-300, -3000, 2, 3, 400), 2);
    assert.equal(spacePageTarget(-300, -3000, 0, 1, 400), 0);
  });

  it("names the Space the finger is aiming at, for the tick as the target changes", () => {
    assert.equal(spaceAimedAt(-150, 1, 3, 400), 1);
    assert.equal(spaceAimedAt(-250, 1, 3, 400), 2);
    assert.equal(spaceAimedAt(250, 1, 3, 400), 0);
  });

  it("blends in the neighbouring Space's background in step with the drag", () => {
    assert.equal(spaceNeighbourShown(-100, 400, 1), 0.25);
    assert.equal(spaceNeighbourShown(-100, 400, -1), 0);
    assert.equal(spaceNeighbourShown(200, 400, -1), 0.5);
    assert.equal(spaceNeighbourShown(-900, 400, 1), 1);
  });

  it("keeps the arriving Space's cards where the finger left them when the Space switches mid-flight", () => {
    assert.equal(spaceShiftAfterEntering(-240, 400, 0, 1), 160);
    assert.equal(spaceShiftAfterEntering(240, 400, 1, 0), -160);
    assert.equal(spaceShiftAfterEntering(0, 400, 0, 2), 400);
    assert.equal(spaceShiftAfterEntering(-240, 400, -1, 1), 0);
  });
});
