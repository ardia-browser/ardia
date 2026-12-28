import assert from "node:assert/strict";
import { test } from "node:test";
import { files, functionBody, production, read } from "../lib/gpui-source.mjs";

const linux = "third_party/gpui/gpui_linux/src";

test("a pinch on Linux reports each step against the update before it (#18701)", () => {
  const senders = files(linux, (path) => path.endsWith(".rs")).filter((path) => /\bpinch_scale = new_absolute_scale;/.test(production(read(path))));
  assert.deepEqual(senders.sort(), [`${linux}/linux/wayland/client.rs`, `${linux}/linux/x11/client.rs`]);
  for (const path of senders) {
    assert.match(production(read(path)), /let zoom_delta = crate::fast::pinch::delta\(previous_scale, new_absolute_scale\);\s*state\.pinch_scale = new_absolute_scale;/, `${path} sends the ratio of two scales, never their difference`);
  }
});

test("a closing Wayland window's popups go before its overlays, renderer and shell surface (#18701)", () => {
  const composition = production(read(`${linux}/fast/composition/wayland.rs`));
  assert.match(composition, /fn destroy\(&mut self\) \{\s*crate::fast::popup_host::wayland::destroyed\(&self\.window_surface\.id\(\)\);\s*for \(_, mut surface\) in self\.gpui_surfaces\.drain\(\)/);
  const client = production(read(`${linux}/linux/wayland/client.rs`));
  assert.doesNotMatch(functionBody(client, "drop_window"), /popup_host/, "the client is borrowed there, and removing a popup borrows it again");
  const drop = /impl Drop for WaylandWindow \{[\s\S]*?\n\}/.exec(production(read(`${linux}/linux/wayland/window.rs`)))?.[0] ?? "";
  const order = ["Composition::destroy(&state.fast_composition)", "state.renderer.take()", "state.surface_state.destroy()", "state.surface.destroy()", "client.drop_window("].map((step) => drop.indexOf(step));
  assert.ok(order[0] > 0);
  assert.deepEqual(order, [...order].sort((a, b) => a - b));
});
