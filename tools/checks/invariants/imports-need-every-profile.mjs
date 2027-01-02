import assert from "node:assert/strict";
import { test } from "node:test";
import { app, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const lenient = (code) => /\bchromium_profiles\s*\(/.test(code);

test("an import never takes a partial profile list for the whole one (#16157)", () => {
  assert.ok(lenient("crate::import::chromium_profiles(found, root)"));
  assert.ok(!lenient("crate::import::every_chromium_profile(found, root)"));
  const readers = rust(app).filter((path) => path.includes("/import_run/") && !/\/tests(?:\/|\.rs$)/.test(path));
  assert.ok(readers.some((path) => production(read(path)).includes("every_chromium_profile(")), "this check no longer finds the import's profile list");
  assert.deepEqual(readers.filter((path) => lenient(production(read(path)))), [], "use every_chromium_profile: a profile missing from the list looks like one without a folder, and its tabs come over");
});
