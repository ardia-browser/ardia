import assert from "node:assert/strict";
import test from "node:test";
import { functionBody } from "./gpui-source.mjs";

test("functionBody returns null when no opening brace follows the matched fn", () => {
  assert.equal(functionBody("fn other() { 1 }\nfn target(&self);", "target"), null);
  assert.equal(functionBody("fn target(&self);", "target"), null);
  assert.equal(functionBody("fn target() { 42 }", "target"), "{ 42 }");
});
