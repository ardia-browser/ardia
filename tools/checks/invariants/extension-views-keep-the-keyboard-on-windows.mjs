import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read, ui } from "../../../scripts/lib/gpui-source.mjs";

const folder = `${ui}/window/browser_window`;
const popupFile = `${folder}/popup_focus.rs`;
const panelFile = `${folder}/side_panel_focus.rs`;
const windowFile = `${ui}/window/browser_window.rs`;
const eventsFile = "third_party/gpui/gpui_windows/src/events.rs";

function problems(source) {
  const found = [];
  const body = (file, name) => functionBody(production(source(file)), name) ?? "";
  for (const [file, handoff] of [[popupFile, "hand_keys_to_extension_popup"], [panelFile, "hand_keys_to_side_panel"]]) {
    const text = body(file, handoff);
    if (!/\bkeyboard_is_ours\(window\)/.test(text) || /\bis_window_active\(/.test(text)) {
      found.push(`${handoff} asks keyboard_is_ours: a page in its own window makes is_window_active() false (#13341, #15850)`);
    }
  }
  if (!/window\.is_window_active\(\) \|\| page_has_keyboard_in\(/.test(body(popupFile, "keyboard_is_ours"))) {
    found.push("keyboard_is_ours counts a page of the same window that has the keyboard");
  }
  if (!/HostTopics::PAGE_PRESSED\) \{\s*self\.leave_extension_view_for_pressed_page\(window, cx\);/.test(production(source(windowFile)))) {
    found.push("a pressed page ends the extension view's GPUI focus, or the view takes the keyboard back later");
  }
  const activate = body(eventsFile, "handle_activate_msg");
  const follows = activate.indexOf(".follow_activation(");
  if (follows < 0 || follows > activate.indexOf("active_status_change.take()")) {
    found.push("Windows tells GPUI which hosted view has the keyboard before it says the window is active, or the page takes the keyboard from a clicked extension view");
  }
  const left = body(eventsFile, "handle_kill_focus_msg");
  if (!/WM_KILLFOCUS => self\.handle_kill_focus_msg\(\)/.test(production(source(eventsFile))) || !/\.spawn\(async move \{\s*this\.native_views\.follow_keyboard\(\);/.test(left)) {
    found.push("Windows tells GPUI when a hosted view takes the keyboard from an already active window, once SetFocus has returned (#16035)");
  }
  return found;
}

test("an extension's side panel or popup keeps the keyboard from a page in its own window", () => {
  assert.deepEqual(problems(read), []);
});

test("the check notices when any piece is taken out", () => {
  const without = (file, from, to) => (path) => {
    const text = read(path);
    if (path !== file) return text;
    assert.ok(text.includes(from), `${file} contains ${from}`);
    return text.replace(from, to);
  };
  for (const [file, from, to] of [
    [popupFile, "if !keyboard_is_ours(window) {", "if !window.is_window_active() {"],
    [panelFile, "!super::popup_focus::keyboard_is_ours(window)", "!window.is_window_active()"],
    [popupFile, " || page_has_keyboard_in(window.window_handle().window_id())", ""],
    [windowFile, "self.leave_extension_view_for_pressed_page(window, cx);", ""],
    [eventsFile, "this.native_views.follow_activation(this.hwnd());", ""],
    [eventsFile, "this.native_views.follow_keyboard();", ""],
  ]) {
    assert.equal(problems(without(file, from, to)).length, 1, `${file} without ${from}`);
  }
});
