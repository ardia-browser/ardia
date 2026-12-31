import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const WINDOW = "components/remote_cocoa/app_shim/native_widget_mac_nswindow.mm";
const BRIDGE = "components/remote_cocoa/app_shim/native_widget_ns_window_bridge.mm";
const SCREEN = "ui/display/mac/screen_mac.mm";

const chromium = {
  close: { file: WINDOW, code: String.raw`- (void)maybeRemoveTreeFromOrderingGroups {
  if (!base::FeatureList::IsEnabled(
          remote_cocoa::features::kImmersiveFullscreenSpaceSwitchMitigation)) {
    return;
  }

  // Only remove from groups if this window is not on the active space.
  if (self.onActiveSpace) {
    return;
  }

  // Only remove from groups if the browser is in immersive fullscreen.
  if (![self immersiveFullscreen]) {
    return;
  }

  // Since _removeFromGroups: is not documented it could go away in newer
` },
  bounds: { file: BRIDGE, code: String.raw`  // If the window has focus but is not on the active space and the window was
  // moved to a different display, re-activate it to switch the space to the
  // active window. (crbug.com/1316543)
  if ([window_ isKeyWindow] && ![window_ isOnActiveSpace] &&
      [window_ screen] != previous_screen) {
    SetVisibilityState(WindowVisibilityState::kShowAndActivateWindow);
  }
}
` },
  space: { file: BRIDGE, code: String.raw`void NativeWidgetNSWindowBridge::OnSpaceActivationMayHaveChanged() {
  // Attach any children whose attachment was deferred by OrderChildren() while
  // this window was not on the active space. A window returning to the active
  // space is already visible and may not become the key window (e.g. the
  // immersive fullscreen overlay window), so OnVisibilityChanged() and
  // OnWindowKeyStatusChangedTo() will not be called to order its children.
  if (window_.onActiveSpace) {
    OrderChildren();
  }
  bool is_visible_on_screen = window_.onActiveSpace;
  if (base::FeatureList::IsEnabled(
          ::features::kDetectSpaceChangeViaOcclusion)) {
    is_visible_on_screen =
        is_visible_on_screen ||
        (([window_ occlusionState] & NSWindowOcclusionStateVisible) != 0);
  }
  host_->OnSpaceActivationChanged(is_visible_on_screen);
}
` },
  children: { file: BRIDGE, code: String.raw`void NativeWidgetNSWindowBridge::OrderChildren() {
  // Adding a child to a window that isn't visible on the active space will
  // switch to that space (https://crbug.com/783521, https://crbug.com/798792).
  // Bail here (and call OrderChildren() in a few places) to defer adding
  // children until the window is visible.
  NSWindow* window = window_;
  if (!window.visible || !window.onActiveSpace) {
    return;
  }
  for (NativeWidgetNSWindowBridge* child : child_windows_) {
    if (!child->wants_to_be_visible())
      continue;
    NSWindow* child_window = child->window_;
    if (child->IsWindowModalSheet()) {
      if (!child->window_visible_)
        child->ShowAsModalSheet();
      // Sheets don't need a parentWindow set, and setting one causes graphical
      // glitches (http://crbug.com/605098).
    } else {
      if (child_window.parentWindow == window)
        continue;
      if (immersive_mode_controller_ &&
          immersive_mode_controller_->overlay_window() == child_window) {
        continue;
      }
      [window addChildWindow:child_window ordered:NSWindowAbove];
    }
  }
}
` },
  point: { file: SCREEN, code: String.raw`  gfx::NativeWindow GetLocalProcessWindowAtPoint(
      const gfx::Point& point,
      const std::set<gfx::NativeWindow>& ignore) override {
    const NSPoint ns_point = gfx::ScreenPointToNSPoint(point);

    // Note: NSApp.orderedWindows doesn't include NSPanels.
    for (NSWindow* window in NSApp.orderedWindows) {
      if (ignore.count(gfx::NativeWindow(window))) {
        continue;
      }

      if (!window.onActiveSpace) {
        continue;
      }

      // NativeWidgetMac::Close() calls -orderOut: on NSWindows before actually
      // closing them.
      if (!window.visible) {
        continue;
      }

      if (NSPointInRect(ns_point, window.frame)) {
        return gfx::NativeWindow(window);
      }
    }

    return gfx::NativeWindow();
  }
` },
};

const read = (path) => readFileSync(new URL(`../patches/${path}`, import.meta.url), "utf8");

const hunks = read("series")
  .split("\n")
  .map((line) => line.split(" "))
  .filter(([kind, , systems = "mac"]) => kind === "chromium" && systems.split(",").includes("mac"))
  .flatMap(([, patch]) => read(patch).split(/^--- a\//m).slice(1))
  .flatMap((section) => section.split(/^@@.*\n/m).slice(1).map((body) => {
    const lines = body.split("\n").filter((line) => /^[ +-]/.test(line));
    const side = (other) => lines.filter((line) => !line.startsWith(other)).map((line) => `${line.slice(1)}\n`).join("");
    return { file: section.slice(0, section.indexOf("\n")), before: side("+"), after: side("-") };
  }));

const patched = ({ file, code }) => hunks.reduce((text, hunk) => (hunk.file === file ? text.replace(hunk.before, () => hunk.after) : text), code);

const cpp = (code) => code
  .replace("[window addChildWindow:child_window ordered:NSWindowAbove]", "window->addChildWindow(child_window)")
  .replace(/\[(\w+) (\w+)\]/g, "$1->$2()")
  .replace(/\b(self|window|window_|child_window)\.(onActiveSpace|visible|frame)\b/g, "$1->$2()")
  .replace("child_window.parentWindow", "child_window->parentWindow")
  .replace("in NSApp.orderedWindows", ": NSApp->orderedWindows");

const program = ({ close, bounds, space, children, point }) => `
  #include <cstdio>
  #include <set>
  #include <vector>
  static int asked;
  struct NSWindow {
    bool shown = false, here = false, key = false, immersive = false, under = false, removed = false;
    int display = 0;
    NSWindow* parentWindow = nullptr;
    bool visible() { return shown; }
    bool onActiveSpace() { ++asked; return here; }
    bool isOnActiveSpace() { return onActiveSpace(); }
    bool isKeyWindow() { return key; }
    bool immersiveFullscreen() { return immersive; }
    int screen() { return display; }
    bool frame() { return under; }
    int occlusionState() { return 0; }
    void addChildWindow(NSWindow* child) { child->parentWindow = this; }
  };
  struct Application { std::vector<NSWindow*> orderedWindows; };
  static Application application;
  static Application* NSApp = &application;
  using NSPoint = int;
  static bool NSPointInRect(NSPoint, bool inside) { return inside; }
  static constexpr int NSWindowOcclusionStateVisible = 2;
  namespace gfx {
  using NativeWindow = NSWindow*;
  struct Point {};
  NSPoint ScreenPointToNSPoint(const Point&) { return 0; }
  }
  namespace base { struct FeatureList { static bool IsEnabled(bool on) { return on; } }; }
  namespace features { constexpr bool kDetectSpaceChangeViaOcclusion = false; }
  namespace remote_cocoa::features { constexpr bool kImmersiveFullscreenSpaceSwitchMitigation = true; }
  enum class WindowVisibilityState { kShowAndActivateWindow };
  struct Host { int told = -1; void OnSpaceActivationChanged(bool on) { told = on; } };
  struct Overlay { NSWindow* overlay_window() { return nullptr; } };
  struct NativeWidgetNSWindowBridge {
    NSWindow* window_ = nullptr;
    Host* host_ = nullptr;
    Overlay* immersive_mode_controller_ = nullptr;
    std::vector<NativeWidgetNSWindowBridge*> child_windows_;
    bool window_visible_ = false;
    int activated = 0;
    bool wants_to_be_visible() { return true; }
    bool IsWindowModalSheet() { return false; }
    void ShowAsModalSheet() {}
    void SetVisibilityState(WindowVisibilityState) { ++activated; }
    void SetBounds(int previous_screen) {
      ${cpp(bounds.slice(bounds.indexOf("  if ("), bounds.lastIndexOf("}")))}
    }
    void OnSpaceActivationMayHaveChanged();
    void OrderChildren();
  };
  ${cpp(space)}
  ${cpp(children)}
  void maybeRemoveTreeFromOrderingGroups(NSWindow* self) {
    ${cpp(close.slice(close.indexOf("{\n") + 1, close.indexOf("  // Since _removeFromGroups:")))}
    self->removed = true;
  }
  struct Screen {
    virtual gfx::NativeWindow GetLocalProcessWindowAtPoint(const gfx::Point&, const std::set<gfx::NativeWindow>&) = 0;
  };
  struct ScreenMac : Screen {
    ${cpp(point)}
  };
  int main() {
    for (int bits = 0; bits < 4; ++bits) {
      NSWindow window;
      window.here = bits & 2;
      window.immersive = bits & 1;
      asked = 0;
      maybeRemoveTreeFromOrderingGroups(&window);
      printf("close %d%d %d %d\\n", window.here, window.immersive, window.removed, asked);
    }
    for (int bits = 0; bits < 8; ++bits) {
      NSWindow window;
      window.key = bits & 4;
      window.here = bits & 2;
      window.display = bits & 1;
      NativeWidgetNSWindowBridge bridge;
      bridge.window_ = &window;
      asked = 0;
      bridge.SetBounds(0);
      printf("bounds %d%d%d %d %d\\n", window.key, window.here, window.display, bridge.activated, asked);
    }
    for (int bits = 0; bits < 8; ++bits) {
      NSWindow window, child_window;
      window.shown = bits & 4;
      window.here = bits & 2;
      Host host;
      NativeWidgetNSWindowBridge bridge, child;
      bridge.window_ = &window;
      bridge.host_ = &host;
      child.window_ = &child_window;
      if (bits & 1) bridge.child_windows_.push_back(&child);
      asked = 0;
      bridge.OrderChildren();
      printf("children %d%d%d %d %d\\n", window.shown, window.here, bits & 1, child_window.parentWindow == &window, asked);
      child_window.parentWindow = nullptr;
      asked = 0;
      bridge.OnSpaceActivationMayHaveChanged();
      printf("space %d%d%d %d%d %d\\n", window.shown, window.here, bits & 1, host.told, child_window.parentWindow == &window, asked);
    }
    for (int bits = 0; bits < 8; ++bits) {
      NSWindow window;
      window.shown = bits & 4;
      window.here = bits & 2;
      window.under = bits & 1;
      application.orderedWindows = {&window};
      ScreenMac screen;
      asked = 0;
      const bool found = screen.GetLocalProcessWindowAtPoint({}, {}) == &window;
      printf("point %d%d%d %d %d\\n", window.shown, window.here, window.under, found, asked);
    }
  }
`;

function run(units) {
  const scratch = mkdtempSync(join(tmpdir(), "ardia-space-query-"));
  try {
    const binary = join(scratch, "space");
    execFileSync(process.env.CXX ?? "c++", ["-std=c++20", "-x", "c++", "-", "-o", binary], { input: program(units), timeout: 60_000 });
    return execFileSync(binary, { encoding: "utf8", timeout: 60_000 }).trim().split("\n").map((line) => {
      const [unit, input, result, asked] = line.split(" ");
      return { unit, input, result, asked: Number(asked) };
    });
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

const needed = {
  close: ["closing or ordering out a window", ([, immersive]) => immersive],
  bounds: ["moving a window", ([key, , moved]) => key && moved],
  children: ["ordering a window's children", ([shown, , child]) => shown && child],
  space: ["a change of visibility or Space", ([shown, here, child]) => 1 + (shown && here && child)],
  point: ["finding the window at a point", ([shown, , under]) => shown && under],
};

test("the Mac window code asks which Space a window is on only where the answer changes something", () => {
  const sources = (pick) => Object.fromEntries(Object.entries(chromium).map(([name, unit]) => [name, pick(unit)]));
  const before = run(sources(({ code }) => code));
  const after = run(sources(patched));
  assert.deepEqual(after.map(({ asked, ...rest }) => rest), before.map(({ asked, ...rest }) => rest), "every window ends up as in Chromium");
  for (const { unit, input, asked } of after) {
    const [what, answerMatters] = needed[unit];
    assert.equal(asked, answerMatters([...input].map(Number)), `${what} (${unit} ${input}) asks macOS which Space only when it must`);
  }
});
