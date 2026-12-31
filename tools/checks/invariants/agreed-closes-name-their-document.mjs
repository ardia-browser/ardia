import assert from "node:assert/strict";
import { test } from "node:test";
import { app, engine, functionBody, production, read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const ADAPTERS = [`${engine}/desktop.rs`, `${engine}/macos/mod.rs`, `${engine}/mock.rs`];
const HOSTS = ["engine/linux/src/ardia/linux/ac_linux_app_host.cc", "engine/windows/src/ardia/win/host.cc"];
const dropsDocument = (code) => /\bfn close_agreed\([^)]*,\s*_\w*:\s*i32\s*\)/.test(code) || !/\bdocument\b/.test(functionBody(code, "close_agreed"));

test("a page that agreed to close is closed as the document that agreed, on every engine (#14416)", () => {
  for (const path of ADAPTERS) assert.ok(!dropsDocument(production(read(path))), `${path}: close_agreed must pass on the document`);
  for (const path of HOSTS) {
    const code = withoutComments(read(path), path);
    assert.match(code, /\bcore_\.CloseTab\([\s\S]*?base::Unretained\(this\), key\),\s*args\.FindInt\("agreedDocument"\)\);/, `${path}: tab.close must pass on agreedDocument`);
  }
});

test("a close asks the engine at that moment whether the page wants a question (#14416)", () => {
  const body = functionBody(production(read(`${app}/coordinator/leaving.rs`)), "needs_question");
  assert.match(body, /\.asks_before_leaving\(page\)/, "tab_info is a copy on Linux and Windows and never says that a page asks");
  assert.match(functionBody(production(read(`${engine}/desktop_ops.rs`)), "asks_before_leaving_op"), /"asksBeforeLeaving"/);
});

test("the check sees an adapter that drops the document", () => {
  assert.ok(dropsDocument("fn close_agreed(&self, tab: EngineTabId, _: i32) -> EngineResult<()> { self.close_now(tab) }"));
  assert.ok(dropsDocument("fn close_agreed(&self, tab: EngineTabId, document: i32) -> EngineResult<()> { self.close_now(tab) }"));
  assert.ok(!dropsDocument("fn close_agreed(&self, tab: EngineTabId, document: i32) -> EngineResult<()> { self.close_tab(tab, Some(document)) }"));
});
