import assert from "node:assert/strict";
import test from "node:test";

import { blankFrame } from "./gpui-ux-invariants.mjs";

test("one white, black or transparent compositor frame counts as a flash", () => {
  const fixture = { total: 10_000, white: 110, black: 340, transparent: 0 };
  assert.equal(blankFrame(fixture), undefined);
  for (const color of ["white", "black", "transparent"]) {
    assert.equal(blankFrame({ ...fixture, [color]: 9_700 }), color);
    assert.equal(blankFrame({ ...fixture, [color]: 9_699 }), undefined);
  }
  assert.equal(blankFrame({ blank: "capture returned no window content" }), "capture returned no window content");
  assert.equal(blankFrame({ ready: true }), undefined);
});
