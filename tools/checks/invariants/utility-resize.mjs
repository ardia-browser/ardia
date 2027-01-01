import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

test("resizing an inactive Windows utility keeps keyboard focus and the window stack", () => {
  const source = production(read("third_party/gpui/gpui_windows/src/window.rs"));
  const resize = functionBody(source, "resize");
  assert.match(resize, /SetWindowPos\([\s\S]*\bSWP_NOACTIVATE\b/);
  assert.match(resize, /SetWindowPos\([\s\S]*\bSWP_NOZORDER\b/);
});
