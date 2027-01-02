import assert from "node:assert/strict";
import { test } from "node:test";
import { allFiles, read } from "../../../scripts/lib/gpui-source.mjs";

const INSTALL = /assert!\(\s*unsafe \{ ardia_instant_sheets_install\(\) \}/;
const isRustTest = (path) => /(^|[/_])tests?(\/.*)?\.rs$/.test(path);
const sheets = (source) => [...source.matchAll(/\bbeginSheet(ModalForWindow)?:/g)].map(({ index }) => source.slice(0, index));
const slides = (source) => sheets(source).some((before) => !INSTALL.test(before.slice(before.search(/\bfn \w+(?![\s\S]*\bfn \w+)/))));

test("a Rust test that opens real sheets turns AppKit's slide off first, as the app does", () => {
  const opening = allFiles("crates", isRustTest).filter((path) => sheets(read(path)).length > 0);
  assert.ok(opening.includes("crates/app/src/control_doorbell/macos_tests.rs"), opening.join("\n"));
  assert.deepEqual(opening.filter((path) => slides(read(path))), [], "call ardia_instant_sheets_install() in the function that opens the sheet, before it: every slide blocks the test");
});

test("only setup in the function that opens the sheet counts, in every test folder", () => {
  const install = "assert!(unsafe { ardia_instant_sheets_install() });";
  const open = "msg_send![parent, beginSheet: sheet];";
  assert.equal(slides(`fn sheet() { ${install} ${open} }`), false);
  assert.equal(slides(`fn sheet() { ${open} }`), true);
  assert.equal(slides(`fn sheet() { ${open} ${install} }`), true);
  assert.equal(slides(`fn other() { ${install} }\nfn sheet() { ${open} }`), true);
  assert.equal(slides(`fn sheet() { ${install} ${open} }\nfn second() { ${open} }`), true);
  for (const path of ["crates/a/tests/sheet.rs", "crates/a/src/b/tests/sheet.rs", "crates/a/src/b/macos_tests.rs", "crates/a/src/tests.rs"]) assert.ok(isRustTest(path), path);
  assert.ok(allFiles("crates", isRustTest).some((path) => /^crates\/\w+\/tests\//.test(path)));
});
