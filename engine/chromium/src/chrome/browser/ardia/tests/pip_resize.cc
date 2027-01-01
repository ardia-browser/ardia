#include <algorithm>
#include <cassert>
#include <cmath>
#include <optional>

enum {
  HTNOWHERE,
  HTCLIENT,
  HTCAPTION,
  HTLEFT,
  HTRIGHT,
  HTTOP,
  HTBOTTOM,
  HTTOPLEFT,
  HTTOPRIGHT,
  HTBOTTOMLEFT,
  HTBOTTOMRIGHT
};

namespace gfx {
struct Size {
  int w, h;
  int width() const { return w; }
  int height() const { return h; }
  bool IsEmpty() const { return !w || !h; }
  bool operator==(const Size&) const = default;
};
struct Point {
  int a, b;
  int x() const { return a; }
  int y() const { return b; }
};
struct Rect {
  Size s;
  Size size() const { return s; }
};
}

namespace ui {
constexpr int EF_LEFT_MOUSE_BUTTON = 1;
bool IsResizingComponent(int edge) {
  return edge >= HTLEFT;
}
namespace mojom {
enum class CursorType {
  kEastWestResize,
  kNorthSouthResize,
  kNorthEastSouthWestResize,
  kNorthWestSouthEastResize
};
}
enum class EventType {
  kMousePressed,
  kMouseDragged,
  kMouseReleased,
  kMouseMoved,
  kMouseEntered,
  kGestureScrollBegin,
  kGestureScrollUpdate,
  kGestureScrollEnd,
  kGestureEnd
};
struct MouseEvent {
  EventType phase;
  gfx::Point point;
  bool left = true;
  bool handled = false;
  EventType type() const { return phase; }
  gfx::Point location() const { return point; }
  bool IsOnlyLeftMouseButton() const { return left; }
  int changed_button_flags() const { return left ? EF_LEFT_MOUSE_BUTTON : 0; }
  void SetHandled() { handled = true; }
};
using GestureEvent = MouseEvent;
}

struct ArdiaVideoOverlayWindow {
  virtual ~ArdiaVideoOverlayWindow() = default;
  virtual int GetNonClientComponent(const gfx::Point&) { return hit; }
  virtual void OnMouseEvent(ui::MouseEvent*) { ++forwarded; }
  virtual void OnGestureEvent(ui::GestureEvent*) { ++forwarded; }
  virtual void OnMouseCaptureLost() { capture = false; }
  bool CanHandleInput() const { return active; }
  gfx::Size GetNaturalSize() { return natural; }
  gfx::Size GetMinimumSize() { return {284, 160}; }
  gfx::Size GetMaximumSize() { return {960, 720}; }
  gfx::Rect GetWindowBoundsInScreen() { return {size}; }
  void SetSize(gfx::Size value) { size = value; }
  void SetCursor(ui::mojom::CursorType) {}
  auto GetWeakPtr() { return this; }
  void SetCapture(void*) { capture = allow_capture; }
  void ReleaseCapture() { OnMouseCaptureLost(); }
  bool HasCapture() { return capture; }
  int hit = HTCLIENT;
  int forwarded = 0;
  bool capture = false, active = true, allow_capture = true;
  gfx::Size natural{1920, 1080}, size{480, 270};
};

#include "window.inc"

int main() {
  using E = ui::EventType;
  WaylandPipWindow window;
  auto mouse = [&](E type, int x, int y, bool left = true) {
    ui::MouseEvent event{type, {x, y}, left};
    window.OnMouseEvent(&event);
    return event.handled;
  };
  struct Edge {
    int hit, x, y;
  };
  constexpr Edge edges[] = {{HTLEFT, -1, 0},       {HTRIGHT, 1, 0},
                            {HTTOP, 0, -1},        {HTBOTTOM, 0, 1},
                            {HTTOPLEFT, -1, -1},   {HTTOPRIGHT, 1, -1},
                            {HTBOTTOMLEFT, -1, 1}, {HTBOTTOMRIGHT, 1, 1}};
  for (auto [edge, x, y] : edges) {
    window.hit = edge;
    for (auto video : {gfx::Size{16, 9}, gfx::Size{9, 16}, gfx::Size{4, 3},
                       gfx::Size{1, 1}}) {
      window.natural = video;
      const int units = 640 / std::max(video.w, video.h);
      const gfx::Size start{video.w * units, video.h * units};
      window.size = start;
      assert(window.GetNonClientComponent({}) == HTCLIENT);
      assert(mouse(E::kMousePressed, 20, 30));
      assert(window.capture);
      for (int delta = -1000; delta <= 1000; ++delta) {
        assert(mouse(E::kMouseDragged, 20 + x * delta, 30 + y * delta));
        auto [w, h] = window.size;
        assert(w >= 284 && w <= 960 && h >= 160 && h <= 720);
        assert(std::abs(w * video.h - h * video.w) * 2 <=
               std::max(video.w, video.h));
        if (delta > 2)
          assert(w > start.w && h > start.h);
        if (delta < -2)
          assert(w < start.w && h < start.h);
        if (!delta)
          assert(window.size == start);
      }
      assert(mouse(E::kMouseReleased, 0, 0));
      assert(!window.capture);
    }
  }
  assert(!window.forwarded);
  window.hit = HTCAPTION;
  assert(window.GetNonClientComponent({}) == HTCAPTION);
  window.hit = HTCLIENT;
  assert(!mouse(E::kMousePressed, 0, 0));
  window.hit = HTRIGHT;
  assert(!mouse(E::kMousePressed, 0, 0, false));
  assert(window.forwarded == 2);
  window.active = false;
  assert(!mouse(E::kMousePressed, 0, 0));
  window.active = true;
  window.natural = {};
  assert(window.GetNonClientComponent({}) == HTRIGHT);
  window.natural = {16, 9};
  window.size = {480, 270};
  assert(mouse(E::kMousePressed, 0, 0));
  assert(mouse(E::kMouseReleased, 0, 0, false));
  assert(window.capture);
  assert(mouse(E::kMouseDragged, 160, -200));
  assert(window.size == gfx::Size(640, 360));
  assert(mouse(E::kMouseDragged, 0, 100));
  assert(window.size == gfx::Size(480, 270));
  window.OnMouseCaptureLost();
  window.allow_capture = false;
  assert(mouse(E::kMousePressed, 0, 0));
  assert(!mouse(E::kMouseDragged, 160, 0));
  assert(window.size == gfx::Size(480, 270));
  ui::GestureEvent begin{E::kGestureScrollBegin, {0, 0}};
  ui::GestureEvent update{E::kGestureScrollUpdate, {160, 0}};
  ui::GestureEvent end{E::kGestureScrollEnd, {160, 0}};
  window.OnGestureEvent(&begin);
  window.OnGestureEvent(&update);
  window.OnGestureEvent(&end);
  window.hit = HTCAPTION;
  assert(window.GetNonClientComponent({}) == HTCAPTION);
  assert(begin.handled && update.handled && end.handled);
  assert(window.size == gfx::Size(640, 360));
}
