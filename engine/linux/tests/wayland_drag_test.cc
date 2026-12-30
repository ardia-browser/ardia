#include <algorithm>
#include <cassert>
#include <cstdint>
#include <iostream>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#define CHECK(condition, ...) assert(condition)
#define VLOG(level) if (false) std::cerr

using wl_fixed_t = int32_t;
inline double wl_fixed_to_double(wl_fixed_t value) { return value / 256.0; }
constexpr uint32_t WL_DATA_DEVICE_MANAGER_DND_ACTION_MOVE = 2;
struct wl_surface {};
struct wl_data_device {};
struct wl_data_offer {
  bool tied_to_source = true;
  bool accepted = false;
};

namespace base {
struct TimeTicks {};
struct NotFatalUntil {
  enum Milestone { M163 };
};
}
namespace gfx {
struct PointF {
  double x = 0;
  double y = 0;
};
}

int live_offers = 0;
bool source_cancelled = false;
int pages_given_the_drop = 0;
wl_surface page, ardia_sidebar, closed_page;

namespace ui {
base::TimeTicks EventTimeForNow() { return {}; }

struct WaylandWindow {};

class WaylandDataOffer {
 public:
  explicit WaylandDataOffer(wl_data_offer* offer) : offer_(offer) { ++live_offers; }
  ~WaylandDataOffer() {
    --live_offers;
    source_cancelled |= offer_->tied_to_source;
  }
  std::vector<std::string> mime_types() const { return {"text/uri-list"}; }
  void SetDndActions(uint32_t) {}
  void Accept(uint32_t, const std::string&) { offer_->accepted = true; }
  void Receive(const std::string&) {}
  void FinishOffer() { offer_->tied_to_source = false; }

 private:
  wl_data_offer* offer_;
};

class DragController {
 public:
  bool started_by_page = false;
  bool IsDragSource() const { return started_by_page; }
  void OnDragOffer(std::unique_ptr<WaylandDataOffer> offer) {
    assert(!offer_);
    offer_ = std::move(offer);
  }
  void OnDragEnter(WaylandWindow* window, const gfx::PointF&, base::TimeTicks, uint32_t serial) {
    window_ = window;
    offer_->Accept(serial, "text/uri-list");
  }
  void OnDragMotion(const gfx::PointF&, base::TimeTicks) {}
  void OnDragLeave(base::TimeTicks) {
    window_ = nullptr;
    offer_.reset();
  }
  void OnDragDrop(base::TimeTicks) {
    if (!window_) {
      return;
    }
    ++pages_given_the_drop;
    offer_->FinishOffer();
    offer_.reset();
  }

 private:
  std::unique_ptr<WaylandDataOffer> offer_;
  WaylandWindow* window_ = nullptr;
};

struct WaylandConnection {
  DragController controller;
  DragController* data_drag_controller() { return &controller; }
  void Flush() {}
};

class WaylandDataDevice {
 public:
  struct TabDrag {
    static constexpr char kMime[] = "application/x-ardia-tab";
    std::unique_ptr<WaylandDataOffer> offer;
    uintptr_t surface = 0;
    gfx::PointF position;
    bool received_drop = false;
  };
  static void OnDataOffer(void*, wl_data_device*, wl_data_offer*);
  static void OnEnter(void*, wl_data_device*, uint32_t, wl_surface*, wl_fixed_t, wl_fixed_t, wl_data_offer*);
  static void OnMotion(void*, wl_data_device*, uint32_t, wl_fixed_t, wl_fixed_t);
  static void OnDrop(void*, wl_data_device*);
  static void OnLeave(void*, wl_data_device*);
  WaylandConnection* connection() { return &connection_; }
  void ResetDragDelegateIfNotDragSource() {
    if (drag_delegate_ && !drag_delegate_->IsDragSource()) {
      drag_delegate_ = nullptr;
    }
  }

  WaylandConnection connection_;
  std::unique_ptr<TabDrag> tab_drag_;
  std::unique_ptr<WaylandDataOffer> foreign_offer_;
  std::unique_ptr<WaylandDataOffer> new_offer_;
  DragController* drag_delegate_ = nullptr;
};
}

namespace wl {
ui::WaylandWindow* RootWindowFromWlSurface(wl_surface* surface) {
  static ui::WaylandWindow window;
  return surface == &page ? &window : nullptr;
}
bool IsChromiumProxy(void* proxy) { return proxy == &page || proxy == &closed_page; }
base::TimeTicks EventMillisecondsToTimeTicks(uint32_t) { return {}; }
}

#pragma GCC diagnostic ignored "-Wunused-parameter"

namespace ui {
#include "wayland_data_device_patched.inc"
}

struct Compositor {
  ui::WaylandDataDevice device;
  std::vector<std::unique_ptr<wl_data_offer>> offers;
  wl_data_offer* offer = nullptr;

  void Enter(wl_surface* surface) {
    offers.push_back(std::make_unique<wl_data_offer>());
    offer = offers.back().get();
    ui::WaylandDataDevice::OnDataOffer(&device, nullptr, offer);
    ui::WaylandDataDevice::OnEnter(&device, nullptr, 1, surface, 0, 0, offer);
    ui::WaylandDataDevice::OnMotion(&device, nullptr, 2, 0, 0);
  }
  void Leave() {
    offer->tied_to_source = false;
    ui::WaylandDataDevice::OnLeave(&device, nullptr);
  }
  void Release() {
    if (offer->accepted) {
      ui::WaylandDataDevice::OnDrop(&device, nullptr);
    } else {
      source_cancelled = true;
    }
    Leave();
  }
};

void Expect(bool met, const char* failure) {
  if (!met) {
    std::cout << failure << "\n";
    std::exit(1);
  }
}

void Reset() {
  source_cancelled = false;
  pages_given_the_drop = 0;
}

int main() {
  {
    Compositor drag;
    drag.Enter(&page);
    drag.Leave();
    drag.Enter(&ardia_sidebar);
    Expect(!source_cancelled, "drag cancelled: its offer was destroyed while it was over Ardia's sidebar");
    drag.Leave();
    Expect(live_offers == 0, "leaving the sidebar kept its offer");
    drag.Enter(&page);
    drag.Release();
    Expect(pages_given_the_drop == 1 && !source_cancelled, "the page past the sidebar never got the drop");
    Expect(live_offers == 0, "an offer outlived the drop");
  }
  Reset();
  {
    Compositor drag;
    drag.Enter(&ardia_sidebar);
    drag.Leave();
    Expect(!source_cancelled && live_offers == 0, "a drag passing over Ardia did not leave it alive");
  }
  Reset();
  {
    Compositor drag;
    drag.Enter(&ardia_sidebar);
    Expect(!drag.offer->accepted, "the sidebar accepted a drag it can't take");
    drag.Release();
    Expect(pages_given_the_drop == 0 && live_offers == 0, "a release over the sidebar was taken or kept its offer");
  }
  for (wl_surface* gone : {static_cast<wl_surface*>(nullptr), &closed_page}) {
    Reset();
    Compositor drag;
    drag.Enter(gone);
    Expect(live_offers == 0, "a window closed under the drag must give its offer back at once");
  }
  Reset();
  {
    Compositor drag;
    drag.device.connection_.controller.started_by_page = true;
    drag.device.drag_delegate_ = &drag.device.connection_.controller;
    drag.Enter(&page);
    drag.Leave();
    drag.Enter(&ardia_sidebar);
    Expect(!source_cancelled, "a drag the page started was cancelled over Ardia's sidebar");
    drag.Leave();
    drag.Enter(&page);
    drag.Release();
    Expect(pages_given_the_drop == 1 && !source_cancelled && live_offers == 0,
           "a drag the page started never dropped past the sidebar");
  }
  constexpr int kCrossings = 6;
  for (bool started_by_page : {false, true}) {
    for (unsigned path = 0; path < 1u << kCrossings; ++path) {
      Reset();
      Compositor drag;
      if (started_by_page) {
        drag.device.connection_.controller.started_by_page = true;
        drag.device.drag_delegate_ = &drag.device.connection_.controller;
      }
      bool over_sidebar = false;
      for (int crossing = 0; crossing < kCrossings; ++crossing) {
        if (crossing) {
          drag.Leave();
          Expect(!source_cancelled && live_offers == 0, "leaving a surface cancelled the drag or kept its offer");
        }
        over_sidebar = path >> crossing & 1;
        drag.Enter(over_sidebar ? &ardia_sidebar : &page);
        Expect(!source_cancelled && live_offers == 1 && drag.offer->accepted != over_sidebar,
               "a crossing lost the drag, or the wrong surface accepted it");
      }
      drag.Release();
      Expect(pages_given_the_drop == !over_sidebar && source_cancelled == over_sidebar && live_offers == 0,
             "a release went to the wrong place or kept its offer");
    }
  }
  std::cout << "ok\n";
}
