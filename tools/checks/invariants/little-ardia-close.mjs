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
