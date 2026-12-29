import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { readCode, root } from "../../../scripts/lib/gpui-source.mjs";

const SOURCES = "third_party/gpui/gpui_windows/src";
const STARTS = /\b(?:CoInitializeEx|OleInitialize)\s*\(/g;
const KEEPS = /keep_factories_loaded\(\);\s*unsafe\s*\{\s*$/;

const unkept = (code) => {
  const tests = code.search(/\bmod tests\s*\{/);
  if (tests < 0) return 0;
  const body = code.slice(tests);
  return [...body.matchAll(STARTS)].filter(({ index }) => !KEEPS.test(body.slice(0, index))).length;
};

test("Windows tests keep COM running before they start it, so one test can't stop it under another", () => {
  const files = readdirSync(join(root, SOURCES), { recursive: true }).filter((name) => name.endsWith(".rs"));
  const started = files.filter((name) => readCode(`${SOURCES}/${name}`).search(STARTS) >= 0);
  assert.ok(started.length >= 3, "the check still finds the tests that start COM");
  assert.deepEqual(files.filter((name) => unkept(readCode(`${SOURCES}/${name}`)) > 0), []);
});

test("the check tells a kept start from a bare one", () => {
  assert.equal(unkept("mod tests { fn a() { unsafe { OleInitialize(None).unwrap() }; } }"), 1);
  assert.equal(unkept("mod tests { fn a() { crate::fast::winrt_factory::keep_factories_loaded(); unsafe { CoInitializeEx(None, X) }; } }"), 0);
  assert.equal(unkept("fn a() { unsafe { OleInitialize(None) }; }"), 0);
});
