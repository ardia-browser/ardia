import assert from "node:assert/strict";
import { test } from "node:test";
import { read, ui, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const BENCHMARK_FILES = [
  `${ui}/tests/hot_path_scaling.rs`,
  `${ui}/tests/list_perf.rs`,
];
const RUST_LITERALS = /\bb?r(#*)"[\s\S]*?"\1|b?"(?:\\[\s\S]|[^"\\])*"|b?'(?:\\.|[^'\\\n])'/g;
const DEBUG_SELECTOR_CALL = /\.(?:drawn|debug_bounds)\s*\(|\.bounds\s*\(\s*[^)\s]|\bsupport::bounds\s*\(/g;

const debugSelectorCalls = (source) => {
  const code = withoutComments(source).replace(RUST_LITERALS, '""');
  return [...code.matchAll(DEBUG_SELECTOR_CALL)].map((match) => match[0].trim());
};

test("UI release benchmarks avoid GPUI debug selectors that are omitted in release builds (#12266)", () => {
  const hits = BENCHMARK_FILES.flatMap((path) =>
    debugSelectorCalls(read(path)).map((call) => `${path}: ${call}`),
  );
  assert.deepEqual(
    hits,
    [],
    "use production layout state (list_motion::row_rect, virtual_list::scroll_handle/visible_items) instead of debug selectors",
  );
});

test("the debug-selector benchmark check catches selector calls and allows ScrollHandle::bounds()", () => {
  const clean = [
    "fn bench(browser: &Browser, key: &str, lead: &TabId) {",
    '    let _ = row_rect(browser.window.as_str(), lead).expect("drawn");',
    "    let viewport = virtual_list::scroll_handle(key.to_owned()).bounds();",
    "    let center = scroll.bounds().center();",
    '    let note = "browser.drawn(cx, sel) browser.bounds(cx, sel)";',
    "    assert!(!viewport.is_empty());",
    "    let _ = (center, note);",
    "}",
  ].join("\n");
  assert.deepEqual(debugSelectorCalls(clean), []);

  const badFixtures = [
    'fn f() { let _ = browser.drawn(cx, tab_selector("tab-row", &lead)).center(); }',
    'fn f() { assert!(browser.bounds(cx, "history-list").is_some()); }',
    'fn f() {\n    let _ = browser\n        .bounds(\n            cx,\n            "downloads-page",\n        );\n}',
    'fn f() { let _ = browser.bounds("history-list"); }',
    'fn f() { let _ = visual.debug_bounds("history-list"); }',
    'fn f() { let _ = support::bounds(&mut visual, "history-list"); }',
  ];
  for (const fixture of badFixtures) {
    assert.equal(debugSelectorCalls(fixture).length, 1, fixture);
  }
});
