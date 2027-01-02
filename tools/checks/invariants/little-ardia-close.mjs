import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

test("Little Ardia hands focus back during the native close, before AppKit raises another window", () => {
  const mac = production(read(`${app}/little_handoff/macos.rs`));
  assert.match(functionBody(mac, "install"), /observe_closing_window_resign_key\(\);/);
  const observer = functionBody(mac, "observe_closing_window_resign_key");
  assert.match(observer, /"NSWindowDidResignKeyNotification",\s*crate::note_center::Queue::Posting,/);
  assert.match(observer, /window_of_native\(native as usize\)[\s\S]*close_consent\.contains_key\(&window\)[\s\S]*closed\(&window\);/, "only the closing window with a pending request can hand back focus");
  assert.match(observer, /isVisible[\s\S]*isMiniaturized[\s\S]*!visible && !minimized/, "changing focus or minimizing alone is not a close");
  assert.doesNotMatch(observer, /later_under|soon_on_main|later_on_main/);
  assert.doesNotMatch(functionBody(mac, "close_asked"), /\b(?:activate|closed)\(/, "the page can still cancel a close request");
  assert.match(functionBody(mac, "closed"), /Closed::ReturnTo\(app\)[\s\S]*activate\(&app\)/);
  const cleanup = functionBody(production(read(`${app}/reconcile.rs`)), "forget_closed_window");
  assert.match(cleanup, /little_handoff::closed\(window\)/, "engine cleanup remains the fallback if the native window is gone");
});

test("the main browser cannot replace Little Ardia during an external focus handoff", () => {
  const mac = production(read(`${app}/little_handoff/macos.rs`));
  const closed = functionBody(mac, "closed");
  assert.match(closed, /else if !activate\(&app\) \{\s*return;\s*\} else \{\s*crate::platform::link_activation::keep_browsers_behind\(\);/, "only a successful return to another app can suppress selection");
  const activation = production(read(`${app}/link_activation/mac/mod.rs`));
  assert.match(functionBody(activation, "keep_browsers_behind"), /snapshot\(\)[\s\S]*steady_browser\(&window\)[\s\S]*skip_next_window_selection/, "only preexisting browser windows behind another app are candidates");
  const bridge = read("crates/engine/src/macos/bridge.mm").split('extern "C" void ardia_bridge_skip_next_window_selection(')[1].split("\n}")[0];
  assert.match(bridge, /@selector\(canBecomeMainWindow\)/, "blocking keyboard focus alone still raises the main window");
  assert.match(bridge, /@selector\(canBecomeKeyWindow\)/);
  assert.match(bridge, /objc_getAssociatedObject\(self_, &skipping\)[\s\S]*return NO;[\s\S]*original\)\(self_, selector\)/, "other windows keep their normal behavior");
  assert.match(bridge, /dispatch_async\(dispatch_get_main_queue\(\)[\s\S]*objc_setAssociatedObject\(live, &skipping, nil,/, "selection must be restored on the next main queue turn");
  assert.doesNotMatch(bridge, /setAlphaValue|setLevel|orderOut|orderFront/, "partly exposed windows must stay visible in the same place");
});
