import { test } from "node:test";
import assert from "node:assert/strict";
import { handsOffFromMenu } from "./menuHandOff.ts";

test("an open iPhone menu hands the edit to the search panel, which starts where the menu's address was", () => {
  assert.equal(handsOffFromMenu("ios", true), true);
});

test("a closed menu or Android opens the search panel the usual way", () => {
  assert.equal(handsOffFromMenu("ios", false), false);
  assert.equal(handsOffFromMenu("android", true), false);
});
