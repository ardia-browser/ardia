#include <algorithm>
#include <array>
#include <cstdint>
#include <cstdlib>
#include <deque>
#include <functional>
#include <iostream>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

struct wl_surface {};
struct wl_pointer {};
struct zwp_pointer_constraints_v1 {};
struct zwp_locked_pointer_v1;
struct zwp_locked_pointer_v1_listener {
  void (*locked)(void*, zwp_locked_pointer_v1*);
  void (*unlocked)(void*, zwp_locked_pointer_v1*);
};
struct zwp_locked_pointer_v1 {
  wl_surface* surface = nullptr;
  const zwp_locked_pointer_v1_listener* listener = nullptr;
  void* data = nullptr;
};
constexpr uint32_t ZWP_POINTER_CONSTRAINTS_V1_LIFETIME_ONESHOT = 1;

std::vector<zwp_locked_pointer_v1*> g_locks;
std::deque<std::function<void()>> g_requests;
std::deque<std::function<void()>> g_events;

void LockRequested(zwp_locked_pointer_v1* lock);
void LockDestroyed(zwp_locked_pointer_v1* lock);
void CursorHinted(zwp_locked_pointer_v1* lock, double x, double y);

zwp_locked_pointer_v1* zwp_pointer_constraints_v1_lock_pointer(zwp_pointer_constraints_v1*, wl_surface* surface,
                                                               wl_pointer*, std::nullptr_t, uint32_t) {
  auto* lock = new zwp_locked_pointer_v1{surface};
  g_locks.push_back(lock);
  g_requests.push_back([lock] { LockRequested(lock); });
  return lock;
}
void zwp_locked_pointer_v1_add_listener(zwp_locked_pointer_v1* lock, const zwp_locked_pointer_v1_listener* listener,
                                        void* data) {
  lock->listener = listener;
  lock->data = data;
}

using wl_fixed_t = double;
double wl_fixed_from_double(double value) { return value; }
void zwp_locked_pointer_v1_set_cursor_position_hint(zwp_locked_pointer_v1* lock, wl_fixed_t x, wl_fixed_t y) {
  g_requests.push_back([=] { CursorHinted(lock, x, y); });
}

namespace wl {
enum class EventDispatchPolicy { kImmediate, kOnFrame };
template <class T>
struct Object {
  T* object = nullptr;
  ~Object() { reset(); }
  T* get() const { return object; }
  explicit operator bool() const { return object; }
  void reset(T* next = nullptr) {
    if (object) LockDestroyed(object);
    object = next;
  }
};
}

namespace base {
template <class T>
struct WeakPtr {
  std::weak_ptr<T> target;
  T* get() const { return target.lock().get(); }
  T* operator->() const { return get(); }
  T& operator*() const { return *get(); }
  explicit operator bool() const { return get(); }
  void reset() { target.reset(); }
};
}

namespace gfx {
struct Vector2dF {
  double dx = 0;
  double dy = 0;
};
struct PointF {
  double left = 0;
  double top = 0;
  auto operator<=>(const PointF&) const = default;
  double x() const { return left; }
  double y() const { return top; }
  PointF operator+(Vector2dF by) const { return {left + by.dx, top + by.dy}; }
  Vector2dF operator-(PointF from) const { return {left - from.left, top - from.top}; }
  PointF& operator+=(Vector2dF by) { return *this = *this + by; }
};
}

using EventFlags = int;
enum { EF_LEFT_MOUSE_BUTTON = 1, EF_MIDDLE_MOUSE_BUTTON = 2, EF_RIGHT_MOUSE_BUTTON = 4,
       EF_BACK_MOUSE_BUTTON = 8, EF_FORWARD_MOUSE_BUTTON = 16 };
int EventTimeForNow() { return 0; }

gfx::PointF g_cursor;
constexpr gfx::PointF kOnPage{400, 330};
constexpr gfx::Vector2dF kPageInHost{190, 50};
constexpr gfx::Vector2dF kStep{570, 40};

struct WaylandWindow;
struct WaylandHostedWindow;
struct WaylandConnection;
struct WaylandSurface {
  wl_surface own;
  WaylandWindow* window = nullptr;
  wl_surface* surface() { return &own; }
  WaylandWindow* root_window() { return window; }
};
struct WaylandWindow : std::enable_shared_from_this<WaylandWindow> {
  WaylandSurface root;
  WaylandSurface* root_surface() { return &root; }
  WaylandHostedWindow* AsWaylandHostedWindow();
  base::WeakPtr<WaylandWindow> AsWeakPtr() { return {weak_from_this()}; }
};
struct WaylandHostedWindow : WaylandWindow {
  wl_surface* host = nullptr;
  wl_surface* host_surface() { return host; }
};
WaylandHostedWindow* WaylandWindow::AsWaylandHostedWindow() { return static_cast<WaylandHostedWindow*>(this); }

struct EventSource {
  WaylandWindow* focused = nullptr;
  int flags = 0;
  int page_buttons = 0;
  int page_moves = 0;
  bool relative = false;
  bool missed = false;
  gfx::PointF location;
  std::deque<std::pair<std::function<void()>, std::function<void()>>> frames;

  void Deliver(std::function<void()> event, std::function<void()> done, wl::EventDispatchPolicy policy) {
    if (focused && policy == wl::EventDispatchPolicy::kOnFrame) {
      frames.emplace_back(std::move(event), std::move(done));
      return;
    }
    if (focused) event();
    if (done) done();
  }
  WaylandWindow* GetCurrentPointerFocusedWindow() { return focused; }
  gfx::PointF GetPointerLocation() const { return location; }
  bool IsPointerButtonPressed(EventFlags mask) const { return flags & mask; }
  void OnPointerMotionEvent(gfx::PointF at, int, wl::EventDispatchPolicy, bool) { location = at; }
  void OnPointerFocusChanged(WaylandWindow* window, gfx::PointF at, int, wl::EventDispatchPolicy policy) {
    if (window) {
      focused = window;
      location = at;
    }
    Deliver([] {}, window ? std::function<void()>() : [this] { focused = nullptr; }, policy);
  }
  void OnPointerFrameEvent() {
    if (!focused) return;
    while (!frames.empty()) {
      auto [event, done] = std::move(frames.front());
      frames.pop_front();
      event();
      if (done) done();
    }
  }
  void Button(int button, bool pressed, wl::EventDispatchPolicy policy) {
    if (!pressed && !(flags & button)) return;
    flags = pressed ? flags | button : flags & ~button;
    missed = missed || (pressed && focused && location != g_cursor && !relative);
    Deliver([=, this] { page_buttons = pressed ? page_buttons | button : page_buttons & ~button; }, {}, policy);
  }
  void Motion(wl::EventDispatchPolicy policy) { Deliver([this] { ++page_moves; }, {}, policy); }
  void EnableRelativePointer() { relative = true; }
  void DisableRelativePointer() { relative = false; }
};

struct WaylandZwpPointerConstraints {
  wl::Object<zwp_locked_pointer_v1> locked_pointer_;
  wl::Object<zwp_locked_pointer_v1> host_locked_pointer_;
  uintptr_t locked_owner_ = 0;
  uintptr_t host_lock_page_surface_ = 0;
  base::WeakPtr<WaylandWindow> hosted_page_;
  bool host_lock_deferred_ = false;
  bool relative_motion_only_ = false;
  std::optional<gfx::PointF> held_location_;
  struct {
    zwp_pointer_constraints_v1* get() { return nullptr; }
  } obj_;
  WaylandConnection* connection_ = nullptr;

  void LockPointer(WaylandSurface* surface, wl_surface* host_surface);
  void UnlockPointer();
  void UnlockOwner(WaylandSurface* owner);
  void OnPointerFrame(wl_surface* entered);
  bool relative_motion_only() const { return relative_motion_only_; }
  bool has_owner() const { return locked_owner_; }
  bool host_locked() const { return !!host_locked_pointer_; }
  void Listen(zwp_locked_pointer_v1* locked_pointer);
  void LockHost(wl_surface* host_surface);
  void EnableRelativeMotion();
  static void OnLocked(void* data, zwp_locked_pointer_v1* locked_pointer);
  static void OnUnlocked(void* data, zwp_locked_pointer_v1*) {
    static_cast<WaylandZwpPointerConstraints*>(data)->UnlockPointer();
  }
};

struct WaylandPointer {
  wl_pointer own;
  wl_surface* entered_surface_ = nullptr;
  bool on_locked_host_ = false;
  base::WeakPtr<WaylandWindow> entered_page_;
  gfx::PointF entered_location_;
  gfx::Vector2dF page_offset_;
  gfx::PointF host_location_;
  WaylandConnection* connection_ = nullptr;
  EventSource* delegate_ = nullptr;
  wl::EventDispatchPolicy policy = wl::EventDispatchPolicy::kImmediate;

  wl_pointer* wl_object() { return &own; }
  wl_surface* entered_surface() const { return entered_surface_; }
  bool HasPressedButton() const { return delegate_->IsPointerButtonPressed(31); }
  gfx::PointF page_location() const { return entered_location_ + page_offset_; }
  std::optional<gfx::PointF> FocusPageLockedOnHost(WaylandHostedWindow& page,
                                                  std::optional<gfx::PointF> held_location);
  void RefreshPageLockedOnHost(bool moved);
  void RestoreUnlockedLocation();
  wl::EventDispatchPolicy GetEventDispatchPolicy() const { return policy; }

  void OnEnter(wl_surface* surface, WaylandWindow* window, gfx::PointF at);
  void OnLeave();
  void OnMotion(gfx::PointF at);
  void OnButton(int button, bool pressed);
  void OnFrame();
};

struct WaylandConnection {
  EventSource source;
  WaylandPointer pointer_;
  WaylandZwpPointerConstraints constraints;
  std::vector<std::pair<std::string, uint32_t>> globals;
  WaylandConnection* seat() { return this; }
  WaylandPointer* pointer() { return &pointer_; }
  EventSource* window_manager() { return &source; }
  EventSource* zwp_relative_pointer_manager() { return &source; }
  WaylandZwpPointerConstraints* zwp_pointer_constraints() { return &constraints; }
  const std::vector<std::pair<std::string, uint32_t>>& available_globals() const { return globals; }
  void Flush() {}
};

int g_host_told = 0;
void (*g_ardia_wayland_hosted_pointer_lock)(void*, bool) = [](void*, bool locked) { g_host_told += locked ? 1 : -1; };

#include "pointer_lock.inc"

void WaylandPointer::OnEnter(wl_surface* surface, WaylandWindow* window, gfx::PointF at) {
  entered_surface_ = surface;
  if (!window) {
    host_location_ = at;
    return;
  }
  entered_page_ = window->AsWeakPtr();
  entered_location_ = at;
  delegate_->OnPointerFocusChanged(window, at, 0, policy);
}
void WaylandPointer::OnLeave() {
  auto* self = this;
  [[maybe_unused]] const int timestamp = 0;
  entered_surface_ = nullptr;
  entered_page_.reset();
#include "pointer_leave.inc"
}
void WaylandPointer::OnMotion(gfx::PointF location) {
  auto* self = this;
#include "pointer_motion.inc"
  delegate_->location = page_location();
  delegate_->Motion(policy);
}
void WaylandPointer::OnButton(int button, bool pressed) {
  if (pressed) {
    RefreshPageLockedOnHost(false);
    RestoreUnlockedLocation();
  }
  delegate_->Button(button, pressed, policy);
}
void WaylandPointer::OnFrame() {
  [[maybe_unused]] auto* self = this;
  delegate_->OnPointerFrameEvent();
#include "pointer_frame.inc"
}
enum Kind { kHyprlandHostFocus, kHyprlandPageFocus, kSwayOrKWin, kMutter, kKinds };
const char* const kKindNames[] = {"hyprland, keyboard on the host", "hyprland, keyboard on the page", "sway or kwin", "mutter"};
enum Operation { kToggle0, kToggle1, kToggle2, kToggle3, kToggle4, kMove, kLock, kUnlock, kUnlockSibling, kDetach,
                 kAttach, kLeave, kReturn, kOperations };
const char* const kOperationNames[] = {"button 1", "button 2", "button 4", "button 8", "button 16", "move", "lock", "unlock",
                                       "unlock sibling", "detach", "attach", "leave", "return"};

struct World;
World* g_world = nullptr;

struct World {
  Kind kind;
  WaylandConnection connection;
  wl_surface host;
  std::shared_ptr<WaylandHostedWindow> page = std::make_shared<WaylandHostedWindow>();
  std::shared_ptr<WaylandHostedWindow> sibling = std::make_shared<WaylandHostedWindow>();
  wl_surface* focus = nullptr;
  zwp_locked_pointer_v1* active = nullptr;
  int physical = 0;
  int pressed = 0;
  int expected = 0;
  bool owns = false;
  std::optional<gfx::PointF> locked_at;

  World(Kind which, wl::EventDispatchPolicy policy) : kind(which) {
    g_world = this;
    g_host_told = 0;
    g_cursor = kOnPage;
    connection.pointer_.connection_ = &connection;
    connection.pointer_.delegate_ = &connection.source;
    connection.pointer_.policy = policy;
    connection.constraints.connection_ = &connection;
    connection.globals = {{"wl_seat", 9}};
    if (Hyprland()) connection.globals.emplace_back("hyprland_surface_manager_v1", 2);
    for (auto& window : {page, sibling}) {
      window->root.window = window.get();
      window->host = &host;
    }
    Focus(Page());
    Settle();
  }
  ~World() {
    connection.constraints.UnlockPointer();
    g_requests.clear();
    g_events.clear();
  }
  bool Hyprland() const { return kind == kHyprlandHostFocus || kind == kHyprlandPageFocus; }
  wl_surface* Page() { return page->root.surface(); }
  gfx::PointF Local() { return focus == &host ? g_cursor + kPageInHost : g_cursor; }
  void Send(std::function<void(WaylandPointer&)> event) {
    g_events.push_back([this, event] { event(connection.pointer_); });
  }
  void Focus(wl_surface* next) {
    if (focus == next) return;
    if (focus) {
      if (Hyprland()) {
        for (int button = 1; button < 32; button *= 2)
          if (pressed & button) Send([button](auto& p) { p.OnButton(button, false); });
      }
      pressed = 0;
      Send([](auto& p) { p.OnLeave(); });
    }
    focus = next;
    if (next) Send([this, next, at = Local()](auto& p) { p.OnEnter(next, next == Page() ? page.get() : nullptr, at); });
    Send([](auto& p) { p.OnFrame(); });
  }
  void Request(zwp_locked_pointer_v1* lock) {
    const bool hosts = kind == kHyprlandHostFocus || kind == kSwayOrKWin;
    if (active || !focus || lock->surface != (hosts ? &host : Page())) return;
    if (Hyprland()) Focus(lock->surface);
    active = lock;
    g_events.push_back([lock] {
      if (std::ranges::count(g_locks, lock)) lock->listener->locked(lock->data, lock);
    });
  }
  void Settle() {
    while (!g_events.empty() || !g_requests.empty()) {
      auto& queue = g_events.empty() ? g_requests : g_events;
      auto next = std::move(queue.front());
      queue.pop_front();
      next();
    }
  }
  bool Run(int operation) {
    auto& source = connection.source;
    source.page_moves = 0;
    std::optional<int> moves;
    if (operation <= kToggle4) {
      const int button = 1 << operation;
      physical ^= button;
      const bool down = physical & button;
      if (focus && (down || (pressed & button))) {
        pressed = down ? pressed | button : pressed & ~button;
        if (down && page->host) expected |= button;
        Send([button, down](auto& p) { p.OnButton(button, down); });
        Send([](auto& p) { p.OnFrame(); });
      }
      if (!down) expected &= ~button;
    } else if (operation == kMove) {
      if (!focus || !page->host) return false;
      const gfx::PointF from = active ? source.location : g_cursor;
      const gfx::Vector2dF step = from > kOnPage ? gfx::Vector2dF{-kStep.dx, -kStep.dy} : kStep;
      if (source.relative) {
        g_events.push_back([&source, step] {
          source.location += step;
          source.Motion(wl::EventDispatchPolicy::kImmediate);
        });
      }
      if (!active) {
        g_cursor += step;
        if (!pressed) Focus(Page());
        Send([at = Local()](auto& p) { p.OnMotion(at); });
        Send([](auto& p) { p.OnFrame(); });
      }
      moves = focus == Page() || active || expected ? 1 : 0;
    } else if (operation == kLock) {
      if (owns || !page->host || !focus) return false;
      owns = true;
      locked_at = g_cursor;
      connection.constraints.LockPointer(&page->root, page->host);
    } else if (operation == kUnlock || operation == kDetach) {
      if (operation == kDetach ? !page->host : !owns) return false;
      owns = false;
      connection.constraints.UnlockOwner(&page->root);
      if (operation == kDetach) page->host = nullptr;
    } else if (operation == kUnlockSibling) {
      connection.constraints.UnlockOwner(&sibling->root);
    } else if (operation == kAttach) {
      if (page->host || physical || focus != Page()) return false;
      page->host = &host;
    } else if (operation == kLeave) {
      if (!focus || active || (physical && !Hyprland())) return false;
      Focus(nullptr);
      expected = 0;
      locked_at.reset();
    } else {
      if (focus || physical) return false;
      g_cursor = kOnPage;
      Focus(Page());
      for (auto* lock : std::vector(g_locks)) Request(lock);
    }
    Settle();
    Check(!moves || source.page_moves == *moves, "a movement reaches the page once");
    return true;
  }
  void Check(bool holds, const char* rule) {
    if (!holds && !broken) broken = rule;
  }
  void CheckAll() {
    auto& client = connection;
    const bool held = client.pointer_.HasPressedButton();
    Check(!page->host || client.source.page_buttons == expected, "the page sees the buttons that are down");
    Check(g_host_told == (owns ? 1 : 0), "the app is told of a lock and its end once");
    Check(!client.source.missed, "a press lands where the cursor is");
    if (!owns) Check(g_locks.empty() && !client.source.relative && !active, "nothing stays locked after the page lets go");
    if (owns && focus && !(held && kind == kHyprlandHostFocus)) Check(active, "the compositor holds the pointer");
    Check(!owns || !active || !locked_at || g_cursor == *locked_at, "the cursor is where it was when the page asked for the lock");
    if (owns && focus) Check(client.source.relative, "a page with the lock gets relative motion");
    if (owns && !focus) Check(!client.source.relative, "no relative motion is asked for while the pointer is elsewhere");
  }
  auto State() {
    auto& c = connection.constraints;
    auto slot = [this](wl_surface* surface) { return !surface ? 0 : surface == Page() ? 1 : 2; };
    return std::tuple(physical, pressed, expected, owns, !!page->host, slot(focus), active ? slot(active->surface) : 0,
                      !!c.locked_pointer_, !!c.host_locked_pointer_, c.host_lock_deferred_, c.relative_motion_only_,
                      connection.source.relative, connection.source.flags, connection.source.page_buttons,
                      !!connection.source.focused, connection.pointer_.on_locked_host_,
                      slot(connection.pointer_.entered_surface_), connection.source.frames.size(),
                      connection.source.location, g_cursor,
                      owns ? locked_at : std::nullopt, c.held_location_, connection.pointer_.entered_location_,
                      focus == &host ? connection.pointer_.host_location_ : gfx::PointF());
  }
  const char* broken = nullptr;
};

void LockRequested(zwp_locked_pointer_v1* lock) {
  if (std::ranges::count(g_locks, lock)) g_world->Request(lock);
}
void LockDestroyed(zwp_locked_pointer_v1* lock) {
  std::erase(g_locks, lock);
  if (g_world->active == lock) g_world->active = nullptr;
  delete lock;
}

void CursorHinted(zwp_locked_pointer_v1* lock, double x, double y) {
  if (!std::ranges::count(g_locks, lock) || g_world->active != lock) return;
  g_cursor = gfx::PointF{x, y} + gfx::Vector2dF{-kPageInHost.dx, -kPageInHost.dy};
}

int main() {
  size_t states = 0;
  int failures = 0;
  for (int kind = 0; kind < kKinds; ++kind) {
    for (auto policy : {wl::EventDispatchPolicy::kImmediate, wl::EventDispatchPolicy::kOnFrame}) {
      std::map<decltype(std::declval<World>().State()), bool> seen;
      std::map<std::string, std::string> broken;
      std::deque<std::vector<int>> paths;
      for (int mask = 0; mask < 32; ++mask) {
        std::vector<int> path;
        for (int bit = 0; bit < 5; ++bit)
          if (mask & (1 << bit)) path.push_back(bit);
        path.push_back(kLock);
        paths.push_back(path);
      }
      while (!paths.empty()) {
        const auto path = std::move(paths.front());
        paths.pop_front();
        World world(static_cast<Kind>(kind), policy);
        bool possible = true;
        for (int operation : path) possible = possible && world.Run(operation);
        if (!possible) continue;
        world.CheckAll();
        if (world.broken) {
          std::string steps;
          for (int operation : path) steps += std::string(steps.empty() ? "" : ", ") + kOperationNames[operation];
          broken.emplace(world.broken, steps);
          continue;
        }
        if (!seen.emplace(world.State(), true).second) continue;
        for (int operation = 0; operation < kOperations; ++operation) {
          auto next = path;
          next.push_back(operation);
          paths.push_back(next);
        }
      }
      states += seen.size();
      for (auto& [rule, steps] : broken) {
        ++failures;
        std::cout << kKindNames[kind] << ": not true that " << rule << " after: " << steps << "\n";
      }
    }
  }
  if (failures) return 1;
  std::cout << "ok " << states << "\n";
}
