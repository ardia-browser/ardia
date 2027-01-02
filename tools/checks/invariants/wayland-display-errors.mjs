import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const wayland = "third_party/gpui/gpui_linux/src/linux/wayland";
const client = production(read(wayland + "/client.rs"));

test("Wayland window teardown and late serial lookups tolerate a gone client (#20476)", () => {
  assert.doesNotMatch(client, /\.mouse_location\s*\.\s*(?:unwrap|expect)\s*\(/);
  for (const name of ["get_serial", "drop_window"]) {
    const body = functionBody(client, name);
    assert.ok(body);
    assert.doesNotMatch(body, /\.(?:get_client|unwrap|expect)\s*\(/);
  }
});

test("XDG string requests go through the wire format checks (#20476)", () => {
  const window = production(read(wayland + "/window.rs"));
  assert.doesNotMatch(window, /\.(?:set_title|set_app_id)\s*\((?!\s*truncate_wayland_wire_string\()/);
  const activate = functionBody(client, "activate_surface");
  assert.match(activate, /!token\.contains\('\\0'\)/);
  assert.doesNotMatch(client.replace(activate, ""), /\bactivation\.activate\(/);
});
