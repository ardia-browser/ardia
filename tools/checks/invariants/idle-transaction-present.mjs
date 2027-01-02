import assert from "node:assert/strict";
import { test } from "node:test";
import { maskLiterals, production, read, rustFns } from "../../../scripts/lib/gpui-source.mjs";

const body = (path, name) => {
  const fn = rustFns(maskLiterals(production(read(path)))).find((item) => item.name === name);
  assert.ok(fn, `${path}::${name}`);
  return fn.body;
};

test("macOS idle detach, deferred present and gesture exit never strand transient transaction flags", () => {
  const mac = "third_party/gpui/gpui_macos/src/window";
  const metal = "third_party/gpui/gpui_apple/src/metal_renderer.rs";
  const ready = body(`${mac}/deferred_presents.rs`, "present_ready");
  assert.doesNotMatch(ready, /\blet\s+presented_with_transaction\s*=/, "present_ready must not restore a pre-layout transaction snapshot");
  assert.match(ready, /let keep_transactional = lock\.wants_raw_transaction_present\(\);\s*lock\.renderer\s*\.set_presents_with_transaction\(keep_transactional\);/);

  const draw = body(`${mac}.rs`, "draw_scene");
  assert.match(draw, /should_clear_chrome_transaction_after_draw\(/, "draw_scene must clear chrome_transaction once the frame finishes");

  assert.match(body(`${mac}.rs`, "schedule_link_detach"), /Detach::Now => \{[\s\S]*?clear_idle_transaction_state\(\);/);
  assert.match(body(`${mac}/gesture_present.rs`, "tick"), /GestureTransition::Exit[\s\S]*?clear_idle_transaction_state\(\);/);
  assert.match(body(`${mac}.rs`, "recover_frame_source"), /clear_idle_transaction_state\(\);\s*lock\.stop_display_link\(\);/);
  assert.match(body(`${mac}.rs`, "present_commit_frame"), /std::mem::take\(&mut lock\.pending_material_motion\)[\s\S]*?clear_idle_transaction_state\(\);/);

  assert.match(
    body(metal, "transient_transaction"),
    /self\.presents_with_transaction\s*\|\| self\.chrome_transaction\s*\|\| self\.renewal\.pending\(\)\s*\|\| \(self\.chrome_surfaces\.is_showing\(\) && !self\.chrome_surfaces\.is_bound\(\)\)/,
  );
  assert.match(
    body("crates/profile/src/expect/health.rs", "idle_transaction_stuck"),
    /renderer\.transient_transaction\s*\|\| \(renderer\.path\.presents_with_transaction\s*&& !renderer\.handoff\.chrome_surfaces_bound\)/,
  );
});
