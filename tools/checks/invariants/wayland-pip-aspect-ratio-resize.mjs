import assert from "node:assert/strict";
import { test } from "node:test";
import { read, readCode } from "../../../scripts/lib/gpui-source.mjs";

test("Wayland PiP proportional resize preserves native fallback and cleans up drags (#11204)", () => {
  const buildGn = read("engine/chromium/src/chrome/browser/ardia/BUILD.gn");
  const linuxBlock = buildGn.match(/if \(is_linux\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
  assert.match(linuxBlock, /"pip\/ac_pip_wayland_linux\.cc",/);

  const pipWindow = readCode("engine/chromium/src/chrome/browser/ardia/pip/ac_pip_window.cc");
  assert.match(
    pipWindow,
    /#if !BUILDFLAG\(IS_LINUX\)\s*std::unique_ptr<VideoOverlayWindowViews> NewArdiaVideoOverlayWindow\([\s\S]*?\)\s*\{\s*return std::make_unique<ArdiaVideoOverlayWindow>\(controller\);\s*\}\s*#endif/,
  );

  const wayland = readCode("engine/chromium/src/chrome/browser/ardia/pip/ac_pip_wayland_linux.cc");
  assert.match(
    wayland,
    /NewArdiaVideoOverlayWindow\([\s\S]*?\)\s*\{[\s\S]*?supports_global_screen_coordinates[\s\S]*?return std::make_unique<ArdiaVideoOverlayWindow>\(controller\);[\s\S]*?return std::make_unique<WaylandPipWindow>\(controller\);/,
  );

  const getHit = wayland.match(/int GetNonClientComponent\(const gfx::Point& point\) override \{([\s\S]*?)\n  \}/)?.[1] ?? "";
  assert.match(getHit, /ui::IsResizingComponent\(hit\)\s*&&\s*AspectLimits\(\)/);
  assert.doesNotMatch(getHit, /!GetNaturalSize\(\)\.IsEmpty\(\)/);

  const limits = wayland.match(/std::optional<Limits> AspectLimits\(\) \{([\s\S]*?)\n  \}/)?.[1] ?? "";
  assert.match(limits, /video\.IsEmpty\(\)/);
  assert.match(limits, /maximum\.IsEmpty\(\)/);
  assert.match(limits, /minimum\.width\(\) > maximum\.width\(\)/);
  assert.match(limits, /minimum\.height\(\) > maximum\.height\(\)/);
  assert.match(limits, /lower > upper/);

  const resize = wayland.match(/void Resize\(const gfx::Point& point\) \{([\s\S]*?)\n  \}/)?.[1] ?? "";
  assert.match(resize, /if \(const auto limits = AspectLimits\(\)\)/);
  const fallback = resize.match(/\} else \{([\s\S]*?)\n    \}/)?.[1] ?? "";
  assert.match(fallback, /ClampDim\(/);
  assert.doesNotMatch(resize, /if \(lower > upper\)\s*\{\s*return;\s*\}/);

  const mouse = wayland.match(/void OnMouseEvent\(ui::MouseEvent\* event\) override \{([\s\S]*?)\n  \}/)?.[1] ?? "";
  assert.match(mouse, /kMouseMoved\s*&&\s*!event->IsLeftMouseButton\(\)/);
  assert.match(mouse, /SetCapture\(nullptr\);[\s\S]*?if \(alive && !HasCapture\(\)\)\s*\{\s*drag_\.reset\(\);\s*\}/);

  const captureLost = wayland.match(/void OnMouseCaptureLost\(\) override \{([\s\S]*?)\n  \}/)?.[1] ?? "";
  assert.match(captureLost, /drag_\.reset\(\);/);

  const gesture = wayland.match(/void OnGestureEvent\(ui::GestureEvent\* event\) override \{([\s\S]*?)\n  \}/)?.[1] ?? "";
  assert.match(gesture, /!CanHandleInput\(\)/);
  assert.match(gesture, /kGestureScrollEnd/);
  assert.match(gesture, /kScrollFlingStart/);
  assert.match(gesture, /kGestureEnd/);
});
