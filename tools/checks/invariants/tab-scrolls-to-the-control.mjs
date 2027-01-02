import assert from "node:assert/strict";
import { test } from "node:test";
import { maskLiterals, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const ui = "crates/ui/src";
const helper = `${ui}/primitives/focus_reveal.rs`;
const elsewhere = [
  `${ui}/alert/prompt.rs`,
  `${ui}/import/sources.rs`,
  `${ui}/onboarding/mod.rs`,
  `${ui}/window/browser_window.rs`,
];
const files = rust(ui).filter((path) => !path.includes("/tests/") && !path.endsWith("_tests.rs"));

function checkTabScrolls(source) {
  const moves = files.filter((path) => /\.focus_(?:next|prev)(?:_in)?\(/.test(maskLiterals(production(source(path)))));
  assert.deepEqual(moves.sort(), [helper, ...elsewhere].sort(), "Tab in Settings and sheets goes through focus_reveal::tab, which scrolls to where it lands");
  for (const path of [`${ui}/settings/mod.rs`, `${ui}/primitives/sheets.rs`]) assert.match(production(source(path)), /focus_reveal::tab\(/, path);
  for (const path of [`${ui}/settings/slots.rs`, `${ui}/report/sheet.rs`]) assert.match(production(source(path)), /focus_reveal::follows_tab\(/, path);
  assert.match(production(source(`${ui}/primitives/controls/buttons/keyboard.rs`)), /focus_reveal::probe\(\)/, "the focus ring says where the control is");
}

test("Tab in Settings and sheets scrolls to the control it lands on", () => {
  checkTabScrolls(read);
  for (const [path, now, back] of [
    [`${ui}/settings/mod.rs`, "crate::primitives::focus_reveal::tab(None, back, window, cx);", "window.focus_next(cx);"],
    [`${ui}/primitives/sheets.rs`, "super::focus_reveal::tab(Some(&scope), back, window, cx);", "window.focus_next_in(&scope, cx);"],
    [`${ui}/settings/slots.rs`, "focus_reveal::follows_tab(", "focus_reveal::still("],
    [`${ui}/report/sheet.rs`, "focus_reveal::follows_tab(", "focus_reveal::still("],
    [`${ui}/primitives/controls/buttons/keyboard.rs`, ".child(crate::primitives::focus_reveal::probe())", ""],
  ]) {
    assert.ok(read(path).includes(now), `${path}: ${now}`);
    assert.throws(() => checkTabScrolls((asked) => (asked === path ? read(asked).replace(now, back) : read(asked))), assert.AssertionError, path);
  }
});
