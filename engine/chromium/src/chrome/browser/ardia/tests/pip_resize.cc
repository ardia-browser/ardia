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
  bool IsEmpty() const { return w <= 0 || h <= 0; }
  bool operator==(const Size&) const = default;
};
struct Point {
  int a, b;
  int x() const { return a; }
  int y() const { return b; }
  bool operator==(const Point&) const = default;
};
struct Rect {
  Point o;
  Size s;
  Point origin() const { return o; }
  Size size() const { return s; }
};
}

namespace ui {
constexpr int EF_LEFT_MOUSE_BUTTON = 1;
namespace mojom {
enum class CursorType {
  kEastWestResize,
  kNorthSouthResize,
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
  kScrollFlingStart,
  kGestureEnd
};
struct MouseEvent {
  EventType phase;
  gfx::Point point;
  bool left = true;
  bool handled = false;
  EventType type() const { return phase; }
  gfx::Point location() const { return point; }
  bool IsLeftMouseButton() const { return left; }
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
  gfx::Size GetMinimumSize() { return minimum; }
  gfx::Size GetMaximumSize() { return maximum; }
  gfx::Rect GetWindowBoundsInScreen() { return bounds; }
  void SetSize(gfx::Size value) {
    bounds.s = value;
    ++set_size_calls;
  }
  void SetCursor(ui::mojom::CursorType value) { cursor = value; }
  auto GetWeakPtr() { return this; }
  void SetCapture(void*) { capture = allow_capture; }
  void ReleaseCapture() { OnMouseCaptureLost(); }
  bool HasCapture() { return capture; }
  int hit = HTCLIENT;
  int forwarded = 0;
  int set_size_calls = 0;
  bool capture = false, active = true, allow_capture = true;
  gfx::Size natural{1920, 1080}, minimum{284, 160}, maximum{960, 720};
  gfx::Rect bounds{{120, 80}, {480, 270}};
  std::optional<ui::mojom::CursorType> cursor;
};

#include "window.inc"

int main() {
  using E = ui::EventType;
  using C = ui::mojom::CursorType;
  constexpr gfx::Point start_origin{120, 80};
  WaylandPipWindow window;
  auto mouse = [&](E type, int x, int y, bool left = true) {
    ui::MouseEvent event{type, {x, y}, left};
    window.OnMouseEvent(&event);
    return event.handled;
  };
  auto gesture = [&](E type, int x, int y) {
    ui::GestureEvent event{type, {x, y}};
    window.OnGestureEvent(&event);
    return event.handled;
  };
  struct Edge {
    int hit, x, y;
    C cursor;
  };
  constexpr Edge anchored_edges[] = {
      {HTRIGHT, 1, 0, C::kEastWestResize},
      {HTBOTTOM, 0, 1, C::kNorthSouthResize},
      {HTBOTTOMRIGHT, 1, 1, C::kNorthWestSouthEastResize}};
  for (auto [edge, x, y, expected_cursor] : anchored_edges) {
    window.hit = edge;
    for (auto video : {gfx::Size{16, 9}, gfx::Size{9, 16}, gfx::Size{4, 3},
                       gfx::Size{1, 1}}) {
      window.natural = video;
      const int units = 640 / std::max(video.w, video.h);
      const gfx::Size start{video.w * units, video.h * units};
      window.bounds = {start_origin, start};
      window.cursor.reset();
      window.forwarded = 0;
      assert(window.GetNonClientComponent({}) == HTCLIENT);
      assert(!mouse(E::kMouseMoved, 20, 30, false));
      assert(window.forwarded == 1);
      assert(window.cursor == expected_cursor);
      window.forwarded = 0;
      assert(mouse(E::kMousePressed, 20, 30));
      assert(window.capture);
      for (int delta = -1000; delta <= 1000; ++delta) {
        assert(mouse(E::kMouseDragged, 20 + x * delta, 30 + y * delta));
        auto [w, h] = window.bounds.size();
        assert(window.bounds.origin() == start_origin);
        assert(w >= 284 && w <= 960 && h >= 160 && h <= 720);
        assert(std::abs(w * video.h - h * video.w) * 2 <=
               std::max(video.w, video.h));
        if (delta > 2)
          assert(w > start.w && h > start.h);
        if (delta < -2)
          assert(w < start.w && h < start.h);
        if (!delta)
          assert(window.bounds.size() == start);
      }
      assert(mouse(E::kMouseReleased, 0, 0));
      assert(!window.capture);
      assert(!window.forwarded);
    }
  }

  for (int native_edge :
       {HTLEFT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HTBOTTOMLEFT}) {
    window.natural = {16, 9};
    window.minimum = {284, 160};
    window.maximum = {960, 720};
    window.bounds = {start_origin, {480, 270}};
    window.hit = native_edge;
    window.cursor.reset();
    window.forwarded = 0;
    window.set_size_calls = 0;
    assert(window.GetNonClientComponent({}) == native_edge);
    assert(!mouse(E::kMouseMoved, 20, 30, false));
    assert(!window.cursor.has_value());
    assert(!mouse(E::kMousePressed, 20, 30));
    assert(!window.capture);
    assert(!mouse(E::kMouseDragged, 120, 130));
    assert(!mouse(E::kMouseReleased, 120, 130));
    assert(!gesture(E::kGestureScrollBegin, 20, 30));
    assert(!gesture(E::kGestureScrollUpdate, 120, 130));
    assert(window.forwarded == 6);
    assert(window.set_size_calls == 0);
    assert(window.bounds.origin() == start_origin);
    assert(window.bounds.size() == gfx::Size(480, 270));
  }

  window.hit = HTCAPTION;
  assert(window.GetNonClientComponent({}) == HTCAPTION);
  window.hit = HTCLIENT;
  window.forwarded = 0;
  assert(!mouse(E::kMousePressed, 0, 0));
  window.hit = HTRIGHT;
  assert(!mouse(E::kMousePressed, 0, 0, false));
  assert(window.forwarded == 2);
  window.active = false;
  assert(!mouse(E::kMousePressed, 0, 0));
  window.active = true;

  struct Unsupported {
    gfx::Size natural;
    gfx::Size minimum;
    gfx::Size maximum;
  };
  for (auto [video, min_size, max_size] :
       {Unsupported{{9, 32}, {284, 160}, {960, 720}},
        Unsupported{{10, 1}, {284, 160}, {960, 720}},
        Unsupported{{}, {284, 160}, {960, 720}},
        Unsupported{{16, 9}, {284, 160}, {}},
        Unsupported{{16, 9}, {500, 400}, {400, 300}}}) {
    window.natural = video;
    window.minimum = min_size;
    window.maximum = max_size;
    for (int edge : {HTRIGHT, HTBOTTOM, HTBOTTOMRIGHT}) {
      window.hit = edge;
      window.cursor.reset();
      window.forwarded = 0;
      window.set_size_calls = 0;
      assert(window.GetNonClientComponent({}) == edge);
      assert(!mouse(E::kMouseMoved, 0, 0, false));
      assert(!window.cursor.has_value());
      assert(!mouse(E::kMousePressed, 0, 0));
      assert(!window.capture);
      assert(!gesture(E::kGestureScrollBegin, 0, 0));
      assert(window.forwarded == 3);
      assert(window.set_size_calls == 0);
    }
  }

  window.minimum = {284, 160};
  window.maximum = {960, 720};
  window.natural = {16, 9};
  window.bounds = {start_origin, {480, 270}};
  window.hit = HTRIGHT;
  assert(mouse(E::kMousePressed, 0, 0));
  window.natural = {9, 32};
  assert(mouse(E::kMouseDragged, 120, 40));
  assert(window.bounds.size() == gfx::Size(600, 270));
  assert(window.bounds.origin() == start_origin);
  assert(mouse(E::kMouseDragged, 1000, 0));
  assert(window.bounds.size() == gfx::Size(960, 270));
  assert(mouse(E::kMouseDragged, -1000, 0));
  assert(window.bounds.size() == gfx::Size(284, 270));
  window.maximum = {960, 240};
  assert(mouse(E::kMouseDragged, 100, 0));
  assert(window.bounds.size() == gfx::Size(580, 240));
  assert(window.bounds.origin() == start_origin);
  assert(mouse(E::kMouseReleased, 100, 0));
  assert(!window.capture);

  window.minimum = {284, 160};
  window.maximum = {960, 720};
  window.natural = {16, 9};
  window.bounds = {start_origin, {480, 270}};
  window.hit = HTBOTTOM;
  assert(mouse(E::kMousePressed, 0, 0));
  window.natural = {9, 32};
  assert(mouse(E::kMouseDragged, 0, 1000));
  assert(window.bounds.size() == gfx::Size(480, 720));
  assert(mouse(E::kMouseDragged, 0, -1000));
  assert(window.bounds.size() == gfx::Size(480, 160));
  window.maximum = {420, 720};
  assert(mouse(E::kMouseDragged, 0, 100));
  assert(window.bounds.size() == gfx::Size(420, 370));
  assert(window.bounds.origin() == start_origin);
  assert(mouse(E::kMouseReleased, 0, 100));
  assert(!window.capture);

  window.minimum = {284, 160};
  window.maximum = {960, 720};
  window.natural = {16, 9};
  window.bounds = {start_origin, {480, 270}};
  window.hit = HTBOTTOMRIGHT;
  assert(mouse(E::kMousePressed, 0, 0));
  window.natural = {9, 32};
  assert(mouse(E::kMouseDragged, 100, 130));
  assert(window.bounds.size() == gfx::Size(580, 400));
  assert(mouse(E::kMouseDragged, 1000, 1000));
  assert(window.bounds.size() == gfx::Size(960, 720));
  assert(mouse(E::kMouseDragged, -1000, -1000));
  assert(window.bounds.size() == gfx::Size(284, 160));
  assert(window.bounds.origin() == start_origin);
  window.minimum = {500, 400};
  window.maximum = {400, 300};
  assert(mouse(E::kMouseDragged, 200, 200));
  assert(window.bounds.size() == gfx::Size(284, 160));
  assert(mouse(E::kMouseReleased, 200, 200));

  window.minimum = {284, 160};
  window.maximum = {960, 720};
  window.natural = {16, 9};
  window.bounds = {start_origin, {480, 270}};
  window.hit = HTRIGHT;
  assert(mouse(E::kMousePressed, 0, 0));
  assert(mouse(E::kMouseReleased, 0, 0, false));
  assert(window.capture);
  assert(mouse(E::kMouseDragged, 160, -200));
  assert(window.bounds.size() == gfx::Size(640, 360));
  assert(mouse(E::kMouseDragged, 0, 100));
  assert(window.bounds.size() == gfx::Size(480, 270));
  assert(window.bounds.origin() == start_origin);
  window.forwarded = 0;
  window.cursor.reset();
  assert(!mouse(E::kMouseMoved, 10, 10, false));
  assert(!window.capture);
  assert(window.forwarded == 1);
  assert(window.cursor == C::kEastWestResize);
  window.hit = HTCAPTION;
  assert(window.GetNonClientComponent({}) == HTCAPTION);

  window.hit = HTRIGHT;
  window.allow_capture = false;
  assert(mouse(E::kMousePressed, 0, 0));
  assert(!mouse(E::kMouseDragged, 160, 0));
  assert(window.bounds.size() == gfx::Size(480, 270));

  assert(gesture(E::kGestureScrollBegin, 0, 0));
  assert(gesture(E::kGestureScrollUpdate, 160, 0));
  assert(window.bounds.size() == gfx::Size(640, 360));
  assert(window.bounds.origin() == start_origin);
  assert(gesture(E::kGestureScrollEnd, 160, 0));
  window.hit = HTCAPTION;
  assert(window.GetNonClientComponent({}) == HTCAPTION);

  window.hit = HTRIGHT;
  window.bounds = {start_origin, {480, 270}};
  window.forwarded = 0;
  assert(gesture(E::kGestureScrollBegin, 0, 0));
  assert(gesture(E::kGestureScrollUpdate, 160, 0));
  assert(window.bounds.size() == gfx::Size(640, 360));
  assert(gesture(E::kScrollFlingStart, 160, 0));
  assert(!gesture(E::kGestureScrollUpdate, 240, 0));
  assert(window.forwarded == 1);
  assert(window.bounds.size() == gfx::Size(640, 360));

  window.bounds = {start_origin, {480, 270}};
  window.forwarded = 0;
  assert(gesture(E::kGestureScrollBegin, 0, 0));
  window.active = false;
  assert(gesture(E::kGestureScrollUpdate, 160, 0));
  assert(window.bounds.size() == gfx::Size(480, 270));
  window.active = true;
  assert(!gesture(E::kGestureScrollUpdate, 160, 0));
  assert(window.forwarded == 1);
}
