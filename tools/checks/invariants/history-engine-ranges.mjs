import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read } from "../../../scripts/lib/gpui-source.mjs";

test("Chromium clears a time range up to and including its last millisecond and says so (#18460)", () => {
  const engine = read("engine/chromium/src/chrome/browser/ardia/ac_history.cc");
  const call = engine.split("AC_PROFILE_CALL(ac_history_delete_urls)")[1].split("AC_PROFILE_CALL")[0];
  assert.match(call, /FindList\("ranges"\)[^]*\*to < \*from[^]*Error\("invalid time range"\)/);
  assert.match(call, /end_time =[^;]*\*to\)\s*\+\s*base::Milliseconds\(1\)/);
  assert.match(call, /ExpireHistory\([^]*Set\("cleared", true\)[^]*return;[^]*DeleteURLs\(urls\)/);
});

test("a phone never sends a visit inside a range a computer cleared (#18460)", () => {
  const phone = production(read("crates/mobile-sync/src/companion/adapters/history.rs"));
  assert.match(phone, /fresh\.retain\(\|t\| !is_cleared_ms\(/);
  assert.match(phone, /&& !is_cleared_ms\(&cleared, js::millis_of\(mine\)\)/);
});
