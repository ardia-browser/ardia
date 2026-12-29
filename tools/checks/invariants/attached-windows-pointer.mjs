import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, readCode } from "../../../scripts/lib/gpui-source.mjs";

test("Windows crossings wait for native leave tracking before checking re-entry or posting duplicate moves (#19254)", () => {
  const source = readCode("third_party/gpui/gpui_platform/tests/attached_windows.rs");
  const crossings = functionBody(source, "leaving_for_the_page_is_one_exit_per_crossing");
  const hover = functionBody(source, "page_hover_follows_the_pointer");
  assert.doesNotMatch(crossings, /SendMessageW\(\s*hwnd,\s*WM_MOUSEMOVE,\s*None,/);
  assert.match(crossings, /pointer_over\(hwnd, on_chrome,[^;]+;\s*wait_for_leave_tracking\(hwnd\)/);
  assert.match(hover, /wait_for_leave_tracking\(page\);[\s\S]*PostMessageW\(Some\(page\), WM_MOUSEMOVE/);
  assert.match(functionBody(source, "wait_for_leave_tracking"), /pump_until\(\s*\|\|\s*leave_tracked_for\(window\)/);
});
