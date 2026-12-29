import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { root } from "../lib/gpui-source.mjs";

const presenter = "third_party/gpui/gpui_macos/src/fast/menu.rs";
const presenterTest = "crates/ardia-app/tests/macos_harnesses/native_windows.rs";

test("a native menu opens from a window's view, so it shows over another app's full screen (#10802)", () => {
  const callers = execFileSync("git", ["-C", root, "grep", "-l", "--untracked", "popUpMenuPositioningItem", "--", "crates/*.rs", "third_party/gpui/*.rs"], { encoding: "utf8" }).split("\n").filter(Boolean);
  assert.deepEqual(callers.filter((path) => path !== presenter && path !== presenterTest), [],
    "macOS doesn't show a menu without a view over another app's full screen: open it with gpui_macos::present_popup_at_pointer or present_popup, which choose the view");
});
