import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../lib/gpui-source.mjs";

test("a key an input method repeats on Wayland counts as held (#17488)", () => {
  const client = production(read("third_party/gpui/gpui_linux/src/linux/wayland/client.rs"));
  const key = /\n {12}wl_keyboard::Event::Key \{[\s\S]*?\n {12}\}\n/.exec(client)?.[0] ?? "";
  assert.match(functionBody(client, "finish_input_batch"), /state\.fast_resent_keys\.batch_ended\(\);\s*let Some\(window\) = state\.pending_keyboard_leave\.take\(\)/, "every batch ends, also when no keyboard left");
  const [down, up = ""] = key.split("wl_keyboard::KeyState::Released if");
  assert.match(down, /let repeat_delay = state\.repeat\.delay;\s*let repeats = state\.fast_resent_keys\.repeats\(\s*key,\s*time,\s*pressed,\s*Instant::now\(\),\s*repeat_delay,?\s*\);/, "a tap is told from a hold by the desktop's repeat delay");
  assert.match(down, /if pressed && !plan\.modifier \{\s*gpui::note_native_press\(repeats\);\s*\}[\s\S]*if focused_window\.native_keyboard\(\) \{/, "a page's shortcut is told, too, before the page has the key (#17871)");
  assert.match(down, /NativeKey \{[^}]*\brepeat: false,/, "an extension's shortcut never loses a real tap, which KWin can make look like a repeat");
  assert.match(down, /dispatch_native_key\(repeats, [\s\S]*handle_input\(input\)[\s\S]*fast_resent_keys\.handled\(/, "time spent on a press isn't time it was held");
  assert.match(up, /handle_input\(input\);[\s\S]*fast_resent_keys\.handled\(/, "a slow redraw between a release and its press doesn't split a repeat");
});
