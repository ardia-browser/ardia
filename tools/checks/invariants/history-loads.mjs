import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const query = production(read("crates/app/src/history_sync/query.rs"));

test("history queries hold their slot independently of profile invalidation (#20908)", () => {
  const waiting = functionBody(query, "waiting_history_profiles");
  const next = functionBody(query, "next_history_load");
  assert.match(waiting, /if bridge\.history_query\.strong_count\(\) != 0\s*\{\s*return Vec::new\(\);\s*\}/);
  assert.match(next, /history_query = Arc::downgrade\(&load\.ticket\);[\s\S]*?\.query_raw\(/);
  assert.doesNotMatch(functionBody(query, "reload_engine_history"), /history_query/);
});

test("history readiness and reloads use the same engine folder (#20908)", () => {
  const waiting = functionBody(query, "waiting_history_profiles");
  assert.match(waiting, /folders\.insert\(state\.engine_profile\(owner\), retry\)/);
  assert.match(waiting, /folders\.get\(&state\.engine_profile\(profile\)\)/);
  assert.match(functionBody(query, "reload_engine_history"), /state\.engine_profile\(owner\) != engine/);
});
