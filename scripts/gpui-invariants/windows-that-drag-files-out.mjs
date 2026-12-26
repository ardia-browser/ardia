import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read } from "../lib/gpui-source.mjs";

const windowsThatDragFilesOut = {
  "third_party/gpui/gpui_macos/src/window.rs": true,
  "third_party/gpui/gpui_linux/src/linux/wayland/window.rs": true,
  "third_party/gpui/gpui_linux/src/linux/x11/window.rs": true,
  "third_party/gpui/gpui_windows/src/window.rs": false,
};
const wrongEntries = (listed) => Object.entries(listed).flatMap(([path, drags]) => {
  const window = production(read(path)).split(/impl PlatformWindow for \w+ \{/)[1] ?? "";
  const names = ["can_start_external_drag", "start_external_drag"];
  return names.filter((name) => new RegExp(`\\bfn ${name}\\(`).test(window) !== drags).map((name) => `${path}: ${name}`);
});

test("a desktop window that can't drag a file out is listed, since the trait's default refuses without a word (#13162)", () => {
  assert.deepEqual(wrongEntries(windowsThatDragFilesOut), []);
});

test("the list notices a window that is entered wrong", () => {
  for (const [path, drags] of Object.entries(windowsThatDragFilesOut)) {
    assert.equal(wrongEntries({ [path]: !drags }).length, 2, path);
  }
});
