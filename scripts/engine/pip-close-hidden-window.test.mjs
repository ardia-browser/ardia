import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");
const WINDOW_CC = "engine/chromium/src/chrome/browser/ardia/pip/ac_pip_window.cc";
const WINDOW_H = "engine/chromium/src/chrome/browser/ardia/pip/ac_pip_window.h";
const source = read(WINDOW_CC).split("\n");
const header = read(WINDOW_H).split("\n").map((line) => line.trim());

const bodyOf = (name) => {
  const start = source.findIndex((line) => new RegExp(`^\\S.* ArdiaVideoOverlayWindow::${name}\\(`).test(line));
  assert.ok(start >= 0, `${WINDOW_CC} defines ArdiaVideoOverlayWindow::${name}`);
  let open = start;
  while (!source[open].endsWith("{")) {
    open += 1;
  }
  const end = source.findIndex((line, index) => index > open && line === "}");
  assert.ok(end > open, `ArdiaVideoOverlayWindow::${name} ends at a closing brace`);
  return source.slice(open + 1, end).map((line) => line.trimEnd());
};

const before = (lines, first, second) => {
  const a = lines.indexOf(first);
  const b = lines.indexOf(second);
  assert.ok(a >= 0, `missing: ${first}`);
  assert.ok(b >= 0, `missing: ${second}`);
  assert.ok(a < b, `${first} must come before ${second}`);
};

test("the window answers IsVisible() from its own shown state as well as the widget's", () => {
  assert.ok(header.includes("bool IsVisible() const override;"), "the header declares the IsVisible() override");
  assert.ok(header.includes("bool ac_shown_ = false;"), "the header holds the shown state, off until the window is shown");
  assert.deepEqual(bodyOf("IsVisible"), ["  return ac_shown_ || VideoOverlayWindowViews::IsVisible();"]);
});

test("ShowInactive() marks the window shown before the widget is asked to show", () => {
  const body = bodyOf("ShowInactive");
  before(body, "  ac_shown_ = true;", "  views::Widget::ShowInactive();");
});

test("Hide() marks the window not shown first, on every path, so a repeated Close() returns", () => {
  const body = bodyOf("Hide");
  assert.equal(body[0], "  ac_shown_ = false;");
  assert.equal(body.filter((line) => line.includes("ac_shown_")).length, 1);
});

test("a destroyed native widget is not shown, and the controller hears of it after", () => {
  const body = bodyOf("OnNativeWidgetDestroyed");
  before(body, "  ac_shown_ = false;", "  controller_->OnWindowDestroyed(should_pause_video);");
});

test("the engine doc says why the window reports itself visible while shown", () => {
  const row = read("spec/engine/build.md")
    .split("\n")
    .find((line) => line.startsWith("| `chromium-pip-overlay-window.patch` |"));
  assert.ok(row, "the overlay window patch has its row");
  assert.match(row, /`IsVisible\(\)`[^|]*#7764/);
});
