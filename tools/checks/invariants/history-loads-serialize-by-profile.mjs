import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

const sync = read("crates/app/src/history_sync.rs");
const decode = read("crates/app/src/history_sync/decode.rs");

const loadBody = (source) =>
  source.match(/pub\(crate\) fn load_engine_history\(&self\) \{([\s\S]*?)\n    \}/)?.[1] ?? "";

const reloadBody = (source) =>
  source.match(/pub\(crate\) fn reload_engine_history\([^{]*\{([\s\S]*?)\n    \}/)?.[1] ?? "";

const activeQueryGuard =
  /if\s+bridge\.history_query\.is_active\(\)\s*\|\|\s*bridge\s*\.history_loaded\s*\.values\(\)\s*\.any\(\|load\|\s*matches!\(load,\s*HistoryLoadState::Pending\(_\)\)\)\s*\{\s*return;\s*\}/;

const serializesLoads = (source) => {
  const body = loadBody(source);
  return (
    activeQueryGuard.test(body) &&
    /ordered_history_profiles\(&state,\s*&shown_profiles\)/.test(body) &&
    /next_due_load\(loads,\s*now\)/.test(body) &&
    /mark_shared_engine_ready\(&mut bridge,\s*&state,\s*engine\)/.test(body) &&
    !/for profile in state\.profile_order\.iter\(\)/.test(body)
  );
};

const invalidatesSharedReload = (source) => {
  const body = reloadBody(source);
  return /state\.engine_profile\(owner\)\s*==\s*engine/.test(body);
};

const sharesRetries = (source) =>
  /HistoryLoadState::RetryAt\(retry\)\);\s*share_history_retries\(&mut bridge,\s*&state\);/.test(source) &&
  /share_history_retries\(&mut bridge,\s*&state\);\s*let loads = ordered/.test(loadBody(source));

const streamsDecode = (source) =>
  /serde_json::from_slice::<StreamedHistoryReply<MAX_ENTRIES>>\(raw\)/.test(source) &&
  /seq\.next_element::<WireHistoryRow>\(\)\?/.test(source) &&
  /seq\.next_element::<IgnoredAny>\(\)\?/.test(source) &&
  !/struct WireHistoryReply/.test(source);

test("engine history loads serialize per profile, share folders, and stream JSON (#20908)", () => {
  assert.ok(serializesLoads(sync), "load_engine_history must run one active query at a time");
  assert.ok(invalidatesSharedReload(sync), "reload_engine_history must clear sibling profiles sharing data");
  assert.ok(sharesRetries(sync), "a failed load must delay every profile sharing the folder (#20993)");
  assert.ok(streamsDecode(decode), "decode_history_bytes must stream rows without a Vec<WireHistoryRow>");
});

test("reintroducing parallel queries, duplicate shared loads, or buffered replies is caught (#20908)", () => {
  const guardMatch = loadBody(sync).match(activeQueryGuard)?.[0];
  assert.ok(guardMatch, "active query serialization guard must exist");
  for (const [source, check, from, to] of [
    [sync, serializesLoads, guardMatch, ""],
    [sync, serializesLoads, guardMatch, guardMatch.replace("bridge.history_query.is_active()", "false")],
    [sync, serializesLoads, "ordered_history_profiles(&state, &shown_profiles)", "state.profile_order.clone()"],
    [sync, serializesLoads, "next_due_load(loads, now)", "loads.map(|(profile, _)| profile).next()"],
    [sync, serializesLoads, "mark_shared_engine_ready(&mut bridge, &state, engine);", ""],
    [sync, invalidatesSharedReload, "|| state.engine_profile(owner) == engine", ""],
    [sync, sharesRetries, "HistoryLoadState::RetryAt(retry));\n                        share_history_retries(&mut bridge, &state);", "HistoryLoadState::RetryAt(retry));"],
    [sync, sharesRetries, "share_history_retries(&mut bridge, &state);\n            let loads", "let loads"],
    [decode, streamsDecode, "while seq.next_element::<IgnoredAny>()?.is_some() {}", ""],
  ]) {
    assert.ok(source.includes(from));
    assert.ok(!check(source.replace(from, to)), to || "removed");
  }
});
