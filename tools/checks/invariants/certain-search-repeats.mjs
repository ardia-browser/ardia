import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read } from "../../../scripts/lib/gpui-source.mjs";

test("a tap that only looks like a repeat still runs Search with Little Ardia (#16687)", () => {
  const client = production(read("third_party/gpui/gpui_linux/src/linux/wayland/client.rs"));
  assert.match(client, /gpui::NativeRepeat::WorkedOut/, "Wayland works these repeats out from timestamps, and says so");
  const command = production(read("crates/app/src/menu_bridge/commands.rs"));
  assert.match(command, /Command::SearchWithLittleArdia\) => \{\s*if !gpui::key_certainly_repeats\(\) \{\s*self\.toggle_little_search\(None\);/);
  const bar = production(read("crates/ui/src/little_search/held_key.rs"));
  assert.doesNotMatch(command + bar, /\bkey_repeats\(/, "a guess must not swallow a press");
});
