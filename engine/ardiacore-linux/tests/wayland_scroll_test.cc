#include <cassert>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <deque>
#include <functional>
#include <iostream>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#define CHECK(condition, ...) assert(condition)

namespace base {
struct TimeDelta {
  double seconds = 0;
  float InSecondsF() const { return static_cast<float>(seconds); }
  bool operator>(const TimeDelta& other) const { return seconds > other.seconds; }
};
struct TimeTicks {
  double seconds = 0;
  TimeDelta operator-(const TimeTicks& other) const { return {seconds - other.seconds}; }
};
inline TimeDelta Milliseconds(double value) { return {value / 1000}; }
struct NotFatalUntil {
  enum Milestone { M163 };
};
struct Closure {
  std::function<void()> run;
  bool is_null() const { return !run; }
  void Run() && { run(); }
};
inline Closure NullCallback() { return {}; }
template <typename T>
struct WeakPtr {
  std::weak_ptr<T*> flag;
  explicit operator bool() const { return !flag.expired(); }
  T* get() const {
    auto held = flag.lock();
    return held ? *held : nullptr;
  }
};
}

namespace gfx {
struct Vector2dF {
  float dx = 0;
  float dy = 0;
  Vector2dF() = default;
  Vector2dF(float x, float y) : dx(x), dy(y) {}
  float x() const { return dx; }
  float y() const { return dy; }
};
struct PointF {
  float x = 0;
  float y = 0;
};
inline Vector2dF ToRoundedVector2d(const Vector2dF& value) {
  return {std::round(value.x()), std::round(value.y())};
}
}

enum { WL_POINTER_AXIS_VERTICAL_SCROLL = 0, WL_POINTER_AXIS_HORIZONTAL_SCROLL = 1 };
enum : uint32_t {
  WL_POINTER_AXIS_SOURCE_WHEEL = 0,
  WL_POINTER_AXIS_SOURCE_FINGER = 1,
  WL_POINTER_AXIS_SOURCE_CONTINUOUS = 2,
  WL_POINTER_AXIS_SOURCE_WHEEL_TILT = 3,
};

namespace ui {

constexpr int kPointerScrollDataSetMaxSize = 3;
constexpr int kFlingStartTimeoutMs = 200;
constexpr int kGestureScrollFingerCount = 2;
bool IsWaylandUnscaledTouchpadScrollingEnabled() { return false; }
double GetWaylandUnscaledTouchpadScrollingNewFactor() { return 1; }

enum class EventType { kMouseWheel, kScroll, kScrollFlingStart, kScrollFlingCancel };

struct Event {
  EventType type;
  float x;
  float y;
  Event(EventType kind, float across, float down) : type(kind), x(across), y(down) {}
  virtual ~Event() = default;
};
struct MouseWheelEvent : Event {
  static constexpr int kWheelDelta = 120;
  MouseWheelEvent(gfx::Vector2dF offset, gfx::PointF, gfx::PointF, base::TimeTicks, int, int)
      : Event(EventType::kMouseWheel, offset.x(), offset.y()) {}
};
struct ScrollEvent : Event {
  ScrollEvent(EventType kind, gfx::PointF, gfx::PointF, base::TimeTicks, int, float dx, float dy, float, float, int)
      : Event(kind, dx, dy) {}
};

struct WaylandWindow {
  std::shared_ptr<WaylandWindow*> alive = std::make_shared<WaylandWindow*>(this);
  std::vector<Event> heard;
  base::WeakPtr<WaylandWindow> AsWeakPtr() { return {alive}; }
};

struct WaylandWindowManager {
  WaylandWindow* focused = nullptr;
  WaylandWindow* GetCurrentPointerFocusedWindow() { return focused; }
  WaylandWindow* located_events_grabber() { return nullptr; }
};

struct WaylandEventSource {
  struct PointerScrollData {
    std::optional<uint32_t> axis_source;
    float dx = 0;
    float dy = 0;
    base::TimeDelta dt;
    bool is_axis_stop = false;
    bool is_high_resolution = false;
    std::optional<base::TimeTicks> timestamp;
  };
  struct FrameData {
    template <typename E>
    FrameData(const E& heard, base::Closure done) : event(std::make_unique<E>(heard)), completion_cb(std::move(done)) {}
    std::unique_ptr<Event> event;
    base::Closure completion_cb;
  };

  void OnPointerAxisEvent(const gfx::Vector2dF& offset, std::optional<base::TimeTicks> timestamp, bool is_high_resolution);
  void OnPointerFrameEvent();
  void OnPointerAxisSourceEvent(uint32_t axis_source);
  void OnPointerAxisStopEvent(uint32_t axis, base::TimeTicks timestamp);
  gfx::Vector2dF ComputeFlingVelocity();
  void EnsurePointerScrollData(const std::optional<base::TimeTicks>& timestamp);
  void ProcessPointerScrollData();
  void ReleasePressedPointerButtons(WaylandWindow*, base::TimeTicks) {}
  void SetTargetAndDispatchEvent(Event* event, WaylandWindow* window) { window->heard.push_back(*event); }
  base::TimeTicks EventTimeForNow() { return now; }

  base::TimeTicks now{1};
  WaylandWindowManager manager;
  WaylandWindowManager* window_manager_ = &manager;
  bool pending_focus_loss_release_ = false;
  bool is_fling_active_ = false;
  int pointer_flags_ = 0;
  int keyboard_modifiers_ = 0;
  gfx::PointF pointer_location_;
  base::TimeTicks last_pointer_frame_time_{1};
  std::optional<PointerScrollData> pointer_scroll_data_;
  std::deque<PointerScrollData> pointer_scroll_data_set_;
  std::deque<std::unique_ptr<FrameData>> pointer_frames_;
};

#include "wayland_event_source_patched.inc"

}

using ui::EventType;

struct Pointer {
  ui::WaylandEventSource source;

  void Over(ui::WaylandWindow* window) { source.manager.focused = window; }
  void Frame() {
    source.now.seconds += 0.01;
    source.OnPointerFrameEvent();
  }
  void Wheel(float steps) {
    source.OnPointerAxisSourceEvent(WL_POINTER_AXIS_SOURCE_WHEEL);
    source.OnPointerAxisEvent({0, steps * 120}, source.now, false);
    Frame();
  }
  void Fingers(float distance) {
    source.OnPointerAxisSourceEvent(WL_POINTER_AXIS_SOURCE_FINGER);
    source.OnPointerAxisEvent({0, distance}, source.now, false);
    Frame();
  }
  void Lift() {
    source.OnPointerAxisSourceEvent(WL_POINTER_AXIS_SOURCE_FINGER);
    source.OnPointerAxisStopEvent(WL_POINTER_AXIS_VERTICAL_SCROLL, source.now);
    Frame();
  }
};

void Expect(bool holds, const std::string& what) {
  if (holds) return;
  std::cout << "wrong: " << what << "\n";
  std::exit(1);
}

float Total(const ui::WaylandWindow& page, EventType type) {
  float total = 0;
  for (const auto& event : page.heard) total += event.type == type ? event.y : 0;
  return total;
}

int main() {
  {
    Pointer pointer;
    ui::WaylandWindow page;
    for (int step = 0; step < 12; ++step) pointer.Wheel(-1);
    pointer.Over(&page);
    pointer.Frame();
    Expect(page.heard.empty(), "wheel steps over another window reached the page");
    pointer.Wheel(-1);
    Expect(page.heard.size() == 1 && Total(page, EventType::kMouseWheel) == -120, "one step on the page scrolls it one step");
    pointer.Over(nullptr);
    pointer.Wheel(-1);
    pointer.Over(&page);
    pointer.Wheel(1);
    Expect(page.heard.size() == 2 && Total(page, EventType::kMouseWheel) == 0, "leaving and coming back keeps only the page's own steps");
  }
  {
    Pointer pointer;
    ui::WaylandWindow page;
    for (int step = 0; step < 3; ++step) pointer.Fingers(-20);
    pointer.Over(&page);
    pointer.Lift();
    Expect(Total(page, EventType::kScroll) == 0, "a touchpad scroll over another window reached the page");
    Expect(Total(page, EventType::kScrollFlingStart) == 0, "a touchpad scroll over another window flung the page");
  }
  {
    Pointer pointer;
    ui::WaylandWindow page;
    pointer.Over(&page);
    for (int step = 0; step < 3; ++step) pointer.Fingers(-20);
    pointer.Lift();
    Expect(Total(page, EventType::kScroll) == -60, "a touchpad scroll on the page scrolls it");
    Expect(Total(page, EventType::kScrollFlingStart) < 0, "lifting the fingers flings the page");
    pointer.Over(nullptr);
    pointer.Fingers(-20);
    pointer.Over(&page);
    pointer.Fingers(-20);
    int cancelled = 0;
    for (const auto& event : page.heard) cancelled += event.type == EventType::kScrollFlingCancel;
    Expect(cancelled == 1, "the next scroll on the page still stops its fling");
  }
  {
    Pointer pointer;
    ui::WaylandWindow page;
    pointer.Over(&page);
    for (int step = 0; step < 3; ++step) pointer.Fingers(-20);
    pointer.Over(nullptr);
    pointer.Lift();
    pointer.Over(&page);
    pointer.Lift();
    Expect(Total(page, EventType::kScrollFlingStart) == 0, "a scroll that ended over another window flung the page later");
  }
  std::cout << "ok\n";
}
