import assert from "node:assert/strict";
import { test } from "node:test";
import { read, readCode } from "../../../scripts/lib/gpui-source.mjs";

function braceBlock(text, open) {
  assert.equal(text[open], "{", "expected opening brace");
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    if (text[i] === "{") {
      depth += 1;
    } else if (text[i] === "}") {
      depth -= 1;
      if (depth === 0) {
        return { body: text.slice(open + 1, i), end: i };
      }
    }
  }
  assert.fail("unterminated brace block");
}

function methodBody(source, signature) {
  const index = source.indexOf(signature);
  assert.ok(index >= 0, `missing signature: ${signature}`);
  const open = source.indexOf("{", index + signature.length);
  assert.ok(open >= 0, `missing body brace for: ${signature}`);
  return braceBlock(source, open).body;
}

function checkWaylandPipSource(wayland) {
  assert.doesNotMatch(wayland, /\bIsResizingComponent\b/);
  assert.match(
    wayland,
    /NewArdiaVideoOverlayWindow\([\s\S]*?\)\s*\{[\s\S]*?supports_global_screen_coordinates[\s\S]*?return std::make_unique<ArdiaVideoOverlayWindow>\(controller\);[\s\S]*?return std::make_unique<WaylandPipWindow>\(controller\);/,
  );

  const anchored = methodBody(wayland, "static bool IsTopLeftAnchoredEdge(int edge)");
  assert.match(anchored, /return edge == HTRIGHT \|\| edge == HTBOTTOM \|\| edge == HTBOTTOMRIGHT;/);
  assert.doesNotMatch(anchored, /\bHT(?:LEFT|TOP|TOPLEFT|TOPRIGHT|BOTTOMLEFT)\b/);

  const getHit = methodBody(wayland, "int GetNonClientComponent(const gfx::Point& point) override");
  assert.match(getHit, /IsTopLeftAnchoredEdge\(hit\)\s*&&\s*AspectLimits\(\)/);
  assert.doesNotMatch(getHit, /!GetNaturalSize\(\)\.IsEmpty\(\)/);

  const begin = methodBody(wayland, "bool BeginResize(const gfx::Point& point, bool touch)");
  assert.match(begin, /!AspectLimits\(\)/);
  assert.match(begin, /!IsTopLeftAnchoredEdge\(hit\)/);

  const limits = methodBody(wayland, "std::optional<Limits> AspectLimits()");
  assert.match(limits, /video\.IsEmpty\(\)/);
  assert.match(limits, /maximum\.IsEmpty\(\)/);
  assert.match(limits, /minimum\.width\(\) > maximum\.width\(\)/);
  assert.match(limits, /minimum\.height\(\) > maximum\.height\(\)/);
  assert.match(limits, /lower > upper/);

  const resize = methodBody(wayland, "void Resize(const gfx::Point& point)");
  assert.doesNotMatch(resize, /if \(lower > upper\)\s*\{\s*return;\s*\}/);
  const limitsIf = "if (const auto limits = AspectLimits()) {";
  const ifIndex = resize.indexOf(limitsIf);
  assert.ok(ifIndex >= 0, "Resize must guard proportional scaling with AspectLimits()");
  const thenBlock = braceBlock(resize, ifIndex + limitsIf.length - 1);
  const afterThen = resize.slice(thenBlock.end + 1);
  const elseMatch = afterThen.match(/^\s*else\s*\{/);
  assert.ok(elseMatch, "Resize must have an outer fallback else branch");
  const fallback = braceBlock(afterThen, elseMatch[0].length - 1).body;
  assert.match(fallback, /GetMinimumSize\(\)/);
  assert.match(fallback, /GetMaximumSize\(\)/);
  assert.match(fallback, /maximum\.IsEmpty\(\)/);
  assert.match(fallback, /minimum\.width\(\) > maximum\.width\(\)/);
  assert.match(fallback, /minimum\.height\(\) > maximum\.height\(\)/);
  assert.match(fallback, /ClampDim\(target_width,\s*minimum\.width\(\),\s*maximum\.width\(\)\)/);
  assert.match(fallback, /ClampDim\(drag_->size\.width\(\),\s*minimum\.width\(\),\s*maximum\.width\(\)\)/);
  assert.match(fallback, /ClampDim\(target_height,\s*minimum\.height\(\),\s*maximum\.height\(\)\)/);
  assert.match(fallback, /ClampDim\(drag_->size\.height\(\),\s*minimum\.height\(\),\s*maximum\.height\(\)\)/);

  const mouse = methodBody(wayland, "void OnMouseEvent(ui::MouseEvent* event) override");
  assert.match(mouse, /IsTopLeftAnchoredEdge\(hit\)\s*&&\s*AspectLimits\(\)/);
  assert.match(mouse, /kMouseMoved\s*&&\s*!event->IsLeftMouseButton\(\)/);
  assert.match(mouse, /SetCapture\(nullptr\);[\s\S]*?if \(alive && !HasCapture\(\)\)\s*\{\s*drag_\.reset\(\);\s*\}/);

  const captureLost = methodBody(wayland, "void OnMouseCaptureLost() override");
  assert.match(captureLost, /drag_\.reset\(\);/);

  const gesture = methodBody(wayland, "void OnGestureEvent(ui::GestureEvent* event) override");
  assert.match(gesture, /!CanHandleInput\(\)/);
  assert.match(gesture, /kGestureScrollEnd/);
  assert.match(gesture, /kScrollFlingStart/);
  assert.match(gesture, /kGestureEnd/);
}

const VALID_FIXTURE = `
int GetNonClientComponent(const gfx::Point& point) override {
  const int hit = ArdiaVideoOverlayWindow::GetNonClientComponent(point);
  if (IsTopLeftAnchoredEdge(hit) && AspectLimits()) {
    return HTCLIENT;
  }
  return hit;
}
void OnMouseEvent(ui::MouseEvent* event) override {
  if (type == ui::EventType::kMouseMoved && !event->IsLeftMouseButton()) {
    drag_.reset();
  }
  SetCapture(nullptr);
  if (alive && !HasCapture()) {
    drag_.reset();
  }
  const bool resizing = IsTopLeftAnchoredEdge(hit) && AspectLimits();
  if (alive && resizing) {
    SetCursor(CursorForEdge(hit));
  }
}
void OnMouseCaptureLost() override {
  drag_.reset();
}
void OnGestureEvent(ui::GestureEvent* event) override {
  if (!CanHandleInput() || type == ui::EventType::kGestureScrollEnd ||
      type == ui::EventType::kScrollFlingStart ||
      type == ui::EventType::kGestureEnd) {
    drag_.reset();
  }
}
static bool IsTopLeftAnchoredEdge(int edge) {
  return edge == HTRIGHT || edge == HTBOTTOM || edge == HTBOTTOMRIGHT;
}
std::optional<Limits> AspectLimits() {
  if (video.IsEmpty() || maximum.IsEmpty() ||
      minimum.width() > maximum.width() ||
      minimum.height() > maximum.height()) {
    return std::nullopt;
  }
  if (lower > upper) {
    return std::nullopt;
  }
  return Limits{};
}
bool BeginResize(const gfx::Point& point, bool touch) {
  if (drag_ || !AspectLimits()) {
    return false;
  }
  if (!IsTopLeftAnchoredEdge(hit)) {
    return false;
  }
  return true;
}
void Resize(const gfx::Point& point) {
  if (const auto limits = AspectLimits()) {
    if (edge == HTRIGHT) {
      scale = target_width / width;
    } else {
      scale = target_height / height;
    }
    size = gfx::Size(
        ClampDim(width * fitted, limits->minimum.width(), limits->maximum.width()),
        ClampDim(height * fitted, limits->minimum.height(), limits->maximum.height()));
  } else {
    const gfx::Size minimum = GetMinimumSize();
    const gfx::Size maximum = GetMaximumSize();
    if (maximum.IsEmpty() || minimum.width() > maximum.width() ||
        minimum.height() > maximum.height()) {
      return;
    }
    size = gfx::Size(
        horizontal
            ? ClampDim(target_width, minimum.width(), maximum.width())
            : ClampDim(drag_->size.width(), minimum.width(), maximum.width()),
        vertical
            ? ClampDim(target_height, minimum.height(), maximum.height())
            : ClampDim(drag_->size.height(), minimum.height(), maximum.height()));
  }
}
std::unique_ptr<VideoOverlayWindowViews> NewArdiaVideoOverlayWindow(
    content::VideoPictureInPictureWindowController* controller) {
  if (supports_global_screen_coordinates) {
    return std::make_unique<ArdiaVideoOverlayWindow>(controller);
  }
  return std::make_unique<WaylandPipWindow>(controller);
}
`;

test("Wayland PiP proportional resize anchors top-left edges, preserves fallback clamping, and cleans up drags (#20760, #11204)", () => {
  const buildGn = read("engine/chromium/src/chrome/browser/ardia/BUILD.gn");
  const linuxBlock = buildGn.match(/if \(is_linux\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
  assert.match(linuxBlock, /"pip\/ac_pip_wayland_linux\.cc",/);

  const pipWindow = readCode("engine/chromium/src/chrome/browser/ardia/pip/ac_pip_window.cc");
  assert.match(
    pipWindow,
    /#if !BUILDFLAG\(IS_LINUX\)\s*std::unique_ptr<VideoOverlayWindowViews> NewArdiaVideoOverlayWindow\([\s\S]*?\)\s*\{\s*return std::make_unique<ArdiaVideoOverlayWindow>\(controller\);\s*\}\s*#endif/,
  );

  checkWaylandPipSource(readCode("engine/chromium/src/chrome/browser/ardia/pip/ac_pip_wayland_linux.cc"));
});

test("Wayland PiP resize invariant rejects unclamped fallback and left/top edge interception", () => {
  assert.doesNotThrow(() => checkWaylandPipSource(VALID_FIXTURE));

  const unclampedFallback = VALID_FIXTURE
    .replace("ClampDim(target_width, minimum.width(), maximum.width())", "static_cast<int>(target_width)")
    .replace("ClampDim(drag_->size.width(), minimum.width(), maximum.width())", "drag_->size.width()")
    .replace("ClampDim(target_height, minimum.height(), maximum.height())", "static_cast<int>(target_height)")
    .replace("ClampDim(drag_->size.height(), minimum.height(), maximum.height())", "drag_->size.height()");
  assert.throws(() => checkWaylandPipSource(unclampedFallback));

  const withLeftEdge = VALID_FIXTURE.replace(
    "edge == HTRIGHT || edge == HTBOTTOM || edge == HTBOTTOMRIGHT",
    "edge == HTLEFT || edge == HTRIGHT || edge == HTBOTTOM || edge == HTBOTTOMRIGHT",
  );
  assert.throws(() => checkWaylandPipSource(withLeftEdge));

  const hitTestBroad = VALID_FIXTURE.replace(
    "if (IsTopLeftAnchoredEdge(hit) && AspectLimits())",
    "if (ui::IsResizingComponent(hit) && AspectLimits())",
  );
  assert.throws(() => checkWaylandPipSource(hitTestBroad));

  const beginBroad = VALID_FIXTURE.replace(
    "if (!IsTopLeftAnchoredEdge(hit))",
    "if (!ui::IsResizingComponent(hit))",
  );
  assert.throws(() => checkWaylandPipSource(beginBroad));
});
