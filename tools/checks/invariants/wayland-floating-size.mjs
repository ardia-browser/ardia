import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

test("Wayland fits floating windows before committing their first geometry (#19218)", () => {
  const window = production(read("third_party/gpui/gpui_linux/src/linux/wayland/window.rs"));
  const configure = functionBody(window, "handle_xdg_surface_event");
  assert.match(configure, /!self\.is_configured\(\)\s*&& state\.role\.parented\s*&& configure\.size\.is_none\(\)/);
  const fit = configure.indexOf("floating_opening_limit(");
  const resolve = configure.indexOf("configure.resolve_size(");
  const resize = configure.indexOf("self.resize(size)");
  const geometry = configure.indexOf("state.surface_state.set_geometry(");
  assert.ok(fit >= 0 && fit < resolve && resolve < resize && resize < geometry);
  assert.match(configure.slice(resolve, resize), /opening_limit,\s*&mut state\.window_bounds/);
});

test("Wayland records client resizes before a configure can overtake them (#15512)", () => {
  const window = production(read("third_party/gpui/gpui_linux/src/linux/wayland/window.rs"));
  const resize = functionBody(window.slice(window.indexOf("impl PlatformWindow for WaylandWindow")), "resize");
  assert.match(resize, /reposition_popup\([\s\S]*?return;[\s\S]*?request_resize\([\s\S]*?state\.surface_state\.set_geometry\([\s\S]*?\.spawn\(/);
  assert.match(resize, /state\.pending_resize = Some\(requested\);[\s\S]*?\.spawn\([\s\S]*?take_pending_resize\([\s\S]*?state_ptr\.resize\(size\)/);
  const configure = functionBody(window, "handle_xdg_surface_event");
  assert.match(configure, /configure\.resolve_size\([\s\S]*?state\.pending_resize = None;[\s\S]*?self\.resize\(size\)/);
});
