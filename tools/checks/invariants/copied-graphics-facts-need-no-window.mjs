import assert from "node:assert/strict";
import { test } from "node:test";
import { maskLiterals, production, read, rustFns } from "../../../scripts/lib/gpui-source.mjs";

const gpui = "third_party/gpui";
const code = (path) => maskLiterals(production(read(path)));
const fn = (path, name) => rustFns(code(path)).filter((found) => found.name === name);

test("Copy Diagnostics names the graphics card and failed frames with every window closed (#16344)", () => {
  for (const path of [`${gpui}/gpui/src/window.rs`, `${gpui}/gpui_macos/src/window.rs`]) {
    assert.deepEqual(fn(path, "gpu_frame_failures"), [], `${path}: the count belongs to the process, so only the app answers for it`);
  }
  for (const name of ["gpu_specs", "gpu_frame_failures"]) {
    const call = new RegExp(`\\b${name}\\(\\)`);
    for (const [path, owner] of [
      [`${gpui}/gpui/src/app.rs`, "App"],
      [`${gpui}/gpui/src/platform/visual_test.rs`, "VisualTestPlatform"],
      [`${gpui}/gpui_macos/src/platform.rs`, "MacPlatform"],
    ]) {
      const found = fn(path, name);
      assert.equal(found.length, 1, `${owner} answers ${name}`);
      assert.match(found[0].body, call, `${owner} passes ${name} on`);
    }
  }
  const [lines] = fn("crates/app/src/graphics_report.rs", "lines");
  assert.match(lines.body, /\bcx\s*\.gpu_specs\(\)\s*\.or_else\(/, "the app is asked before any window");
  assert.match(lines.body, /\bcx\s*\.gpu_frame_failures\(\)/);
});
