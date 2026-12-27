import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, maskLiterals, production, read } from "../lib/gpui-source.mjs";

test("a Back or Forward that WebKit lost is repeated once, behind the content rules, and never past a Stop (#17912)", () => {
  const body = (file, name) => functionBody(maskLiterals(production(read(`crates/ardia-webkit/src/page/macos/${file}`))), name) ?? "";
  assert.match(body("navigation.rs", "settle_page_decision"), /WKNavigationActionPolicy::Allow\);\s*note_allowed\(/,
    "watch each step from the moment it is allowed");
  assert.match(body("gate.rs", "stop_load"), /\blost_step\b[^;]*\.ended\(\)/, "a Stop ends the watch");
  assert.match(body("lost_steps.rs", "look_again"), /\bearly_stop\b[^;]*\.holding\(\)[^]*\bfirst_load\.waiting\(\)[^]*\bif !still_loading\([^{]*\bstop_waits\b[^{]*\{\s*return [^;]*\.ended\(\);[^]*\.is_lost\([^]*\bqueue_delegate_step\(/,
    "repeat only a step that still loads and that nobody stopped or replaced, and through the gate");
});
