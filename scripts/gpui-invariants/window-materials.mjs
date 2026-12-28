import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../lib/gpui-source.mjs";

const linux = (path) => production(read(`third_party/gpui/gpui_linux/src/${path}.rs`));

test("the installed display alone supplies plugin window capabilities", () => {
  const replace = functionBody(linux("linux/platform"), "replace_connection");
  assert.match(replace, /WINDOW_EFFECTS\.lock\(\) = match &connection/);
  assert.match(replace, /DisplayConnection::Headless\(_\) => crate::WindowEffects::Headless/);
  for (const backend of ["wayland", "x11"]) {
    assert.doesNotMatch(linux(`linux/${backend}/client`), /WINDOW_EFFECTS\.lock/);
  }
});

test("X11 watches the compositor on the same screen as the window alpha visual", () => {
  const client = linux("linux/x11/client");
  const attach = functionBody(client, "attach");
  assert.match(attach, /let root = xcb_connection\.setup\(\)\.roots\[x_root_index\]\.root/);
  assert.match(attach, /x11_compositor::watch\(&xcb_connection, x_root_index\)[\s\S]*check_compositor_present\(&xcb_connection, root\)/);
  assert.match(functionBody(client, "window_effects"), /has_alpha_visual\(&state\.xcb_connection, state\.x_root_index\)/);
  assert.match(functionBody(client, "handle_event"), /XfixesSelectionNotify\(_\) => self\.refresh_compositor\(\)/);
  assert.match(functionBody(client, "refresh_compositor"), /roots\[state\.x_root_index\]\.root/);
  const watch = functionBody(linux("fast/x11_compositor"), "watch");
  assert.match(watch, /_NET_WM_CM_S\{screen\}/);
  for (const event of ["SET_SELECTION_OWNER", "SELECTION_WINDOW_DESTROY", "SELECTION_CLIENT_CLOSE"]) {
    assert.ok(watch.includes(event));
  }
});
