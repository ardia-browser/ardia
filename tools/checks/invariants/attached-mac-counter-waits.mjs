import assert from "node:assert/strict";
import { test } from "node:test";
import { maskLiterals, read, rust, withoutComments } from "../../../scripts/lib/gpui-source.mjs";
import { expressionAt } from "../../../scripts/lib/rust-structure.mjs";

test("macOS attached tests never wait for a counter to equal a number it can pass", () => {
  const exactWaits = (source) => {
    const code = maskLiterals(withoutComments(source));
    return [...code.matchAll(/\brun_main_queue_until\s*\(/g)]
      .map((call) => expressionAt(code, call.index + call[0].length - 1))
      .filter((wait) => /\.\s*get\(\)\s*==\s*[1-9]/.test(wait));
  };
  for (const wait of ["|| seen.get() == 1", "|| { ready() && seen.get() == 12 }"])
    assert.equal(exactWaits(`assert!(run_main_queue_until(${wait}));`).length, 1, wait);
  for (const allowed of [
    "assert!(run_main_queue_until(|| seen.get() >= 1)); assert!(seen.get() == 1);",
    'run_main_queue_until(|| window.debug_state()["renderer"]["unpresented_frames"] == 1);',
  ]) assert.deepEqual(exactWaits(allowed), [], allowed);
  for (const path of ["third_party/gpui/gpui_platform/tests/attached_macos.rs", ...rust("third_party/gpui/gpui_platform/tests/macos")])
    assert.deepEqual(exactWaits(read(path)), [],
      `${path}: the count can pass the number between two looks, so the wait can never end; wait with >= and assert the exact count after`);
});
