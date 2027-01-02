import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

test("a frozen page cannot send a discard on every settings pass after repeated refusals (#20473)", () => {
  const settings = functionBody(production(read(`${app}/reconcile.rs`)), "apply_tab_settings");
  assert.doesNotMatch(settings, /engine\.discard\(/, "go through the bounded frozen-page retry path");
  assert.match(settings, /self\.discard_frozen\(/);
  const source = production(read(`${app}/reconcile/frozen.rs`));
  const discard = functionBody(source, "discard_frozen");
  assert.match(discard, /if [^{]*frozen_refusals[^{}]*self\.defer_frozen_retry\(\)\s*\{\s*return;\s*\}\s*next\.asleep = match engine\.discard\(/);
  assert.match(discard, /Ok\(false\) => engine\s*\.tab_info\([^)]*\)\s*\.is_ok_and\(\|info\| !info\.closed && info\.discarded\)/);
});
