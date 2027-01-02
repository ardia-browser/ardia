import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, maskLiterals, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const ui = "crates/ui/src";
const helper = `${ui}/primitives/focus_reveal.rs`;
const elsewhere = [
  `${ui}/alert/prompt.rs`,
  `${ui}/onboarding/mod.rs`,
  `${ui}/window/browser_window.rs`,
];
const tabUsers = [`${ui}/settings/mod.rs`, `${ui}/primitives/sheets.rs`, `${ui}/import/sources.rs`];
const scrollUsers = [`${ui}/settings/slots.rs`, `${ui}/report/sheet.rs`];
const files = rust(ui).filter((path) => !path.includes("/tests/") && !path.endsWith("_tests.rs"));

function checkTabScrolls(source, paths = files) {
  const moves = paths.filter((path) => /\.focus_(?:next|prev)(?:_in)?\(/.test(maskLiterals(production(source(path)))));
  assert.deepEqual(
    moves.sort(),
    [helper, ...elsewhere].sort(),
    "Tab in Settings, sheets and Import goes through focus_reveal::tab, which scrolls to where it lands",
  );
  for (const path of tabUsers) assert.match(production(source(path)), /focus_reveal::tab\(/, path);
  for (const path of scrollUsers) assert.match(production(source(path)), /focus_reveal::follows_tab\(/, path);
  const windowScrollBody = functionBody(production(source(`${ui}/primitives/sheets.rs`)), "window_scroll_body") ?? "";
  assert.match(windowScrollBody, /focus_reveal::follows_tab\(/, `${ui}/primitives/sheets.rs::window_scroll_body`);
  assert.match(production(source(`${ui}/import/mod.rs`)), /window_scroll_body\(/, `${ui}/import/mod.rs`);
  assert.match(
    production(source(`${ui}/primitives/controls/buttons/keyboard.rs`)),
    /focus_reveal::probe\(\)/,
    "the focus ring says where the control is",
  );
}

test("Tab in Settings, sheets and Import scrolls to the control it lands on", () => {
  checkTabScrolls(read);
  const synthetic = {
    [helper]: "fn tab() { window.focus_next(cx); }",
    [`${ui}/alert/prompt.rs`]: "fn k() { window.focus_next_in(&f, cx); }",
    [`${ui}/onboarding/mod.rs`]: "fn k() { window.focus_prev_in(&f, cx); }",
    [`${ui}/window/browser_window.rs`]: "fn k() { window.focus_next(cx); }",
    [`${ui}/settings/mod.rs`]: "fn k() { focus_reveal::tab(None, back, window, cx); }",
    [`${ui}/primitives/sheets.rs`]:
      "fn sheet_keys() { focus_reveal::tab(Some(&s), back, window, cx); }\npub fn window_scroll_body() { focus_reveal::follows_tab(v, s, t, b); }",
    [`${ui}/import/sources.rs`]: "fn k() { focus_reveal::tab(None, back, window, cx); }",
    [`${ui}/import/mod.rs`]: "fn r() { window_scroll_body(id, pad, &self.scroll, bg, hc, window, body); }",
    [`${ui}/settings/slots.rs`]: "fn r() { focus_reveal::follows_tab(v, s, t, b); }",
    [`${ui}/report/sheet.rs`]: "fn r() { focus_reveal::follows_tab(v, s, t, b); }",
    [`${ui}/primitives/controls/buttons/keyboard.rs`]: "fn r() { focus_reveal::probe(); }",
  };
  const fixturePaths = Object.keys(synthetic);
  const fromFixture = (override = {}) => (path) => override[path] ?? synthetic[path];
  checkTabScrolls(fromFixture(), fixturePaths);
  for (const [label, override] of [
    ["raw focus_next in import/sources.rs", { [`${ui}/import/sources.rs`]: "fn k() { window.focus_next(cx); }" }],
    ["raw focus_prev in import/sources.rs", { [`${ui}/import/sources.rs`]: "fn k() { window.focus_prev(cx); }" }],
    [
      "missing follows_tab in window_scroll_body",
      {
        [`${ui}/primitives/sheets.rs`]:
          "fn sheet_keys() { focus_reveal::tab(Some(&s), back, window, cx); }\npub fn window_scroll_body() { div().track_scroll(s); }",
      },
    ],
    ["missing window_scroll_body in import/mod.rs", { [`${ui}/import/mod.rs`]: "fn r() { div().overflow_y_scroll().track_scroll(&self.scroll); }" }],
    ["raw focus_next in settings/mod.rs", { [`${ui}/settings/mod.rs`]: "fn k() { window.focus_next(cx); }" }],
    ["raw focus_next_in in primitives/sheets.rs", { [`${ui}/primitives/sheets.rs`]: "fn sheet_keys() { window.focus_next_in(&s, cx); }\npub fn window_scroll_body() { focus_reveal::follows_tab(v, s, t, b); }" }],
    ["missing follows_tab in settings/slots.rs", { [`${ui}/settings/slots.rs`]: "fn r() { div().track_scroll(s); }" }],
    ["missing follows_tab in report/sheet.rs", { [`${ui}/report/sheet.rs`]: "fn r() { div().track_scroll(s); }" }],
    ["missing probe in keyboard.rs", { [`${ui}/primitives/controls/buttons/keyboard.rs`]: "fn r() { div(); }" }],
  ]) {
    assert.throws(() => checkTabScrolls(fromFixture(override), fixturePaths), assert.AssertionError, label);
  }
});
