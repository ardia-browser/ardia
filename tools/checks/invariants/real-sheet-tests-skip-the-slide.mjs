import assert from "node:assert/strict";
import { test } from "node:test";
import { allFiles, read } from "../../../scripts/lib/gpui-source.mjs";

const INSTALL = /assert!\(\s*unsafe \{ ardia_instant_sheets_install\(\) \}/;

test("a Rust test that opens real sheets turns AppKit's slide off first, as the app does", () => {
  const opening = allFiles("crates", (path) => /(^|[/_])tests?(\/.*)?\.rs$/.test(path)).filter((path) => /\bbeginSheet(ModalForWindow)?:/.test(read(path)));
  assert.ok(opening.includes("crates/app/src/control_doorbell/macos_tests.rs"), opening.join("\n"));
  const sliding = opening.filter((path) => {
    const source = read(path);
    const installed = source.search(INSTALL);
    return installed < 0 || installed > source.search(/\bbeginSheet(ModalForWindow)?:/);
  });
  assert.deepEqual(sliding, [], "call ardia_instant_sheets_install() before the first sheet: every slide blocks the test");
});
