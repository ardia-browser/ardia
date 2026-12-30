#include <cassert>
#include <cstdint>
#include <iostream>
#include <map>

#include "ardia/linux/ac_linux_page_holes.h"

enum class EventType { kMousePressed, kMouseReleased };
constexpr int WL_POINTER_BUTTON_STATE_PRESSED = 1;
namespace wl {
enum class SerialType { kMousePress };
int EventMillisecondsToTimeTicks(int time) { return time; }
}

struct Location {
  float x() const { return 13.5f; }
  float y() const { return 42; }
};

struct Host {
  struct Attachment {
    std::vector<ardiacore::linux_app::PageHoleCut> click_catchers;
  };
  std::map<uint64_t, Attachment> app_attached_pages_;

  static Host& TheHost() {
    static Host host;
    return host;
  }

#include "catches_click.inc"
};

auto g_ardia_wayland_page_catches_click = &Host::CatchesWaylandClick;

struct Pointer {
  Pointer* connection_ = this;
  Pointer* delegate_ = this;
  void* entered_surface_ = this;
  int pressed = 0;
  int delivered = 0;
  int serials = 0;

  Pointer& serial_tracker() { return *this; }
  void UpdateSerial(wl::SerialType, int) { ++serials; }
  Location GetPointerLocation() { return {}; }
  int GetEventDispatchPolicy() { return 0; }

  void OnPointerButtonEvent(EventType type, int button, int, void*, int,
                            bool allow_unpressed, bool) {
    if (type == EventType::kMousePressed) {
      pressed |= button;
    } else if (allow_unpressed || (pressed & button)) {
      pressed &= ~button;
    } else {
      return;
    }
    ++delivered;
  }

  void Button(int changed_button, int state) {
    auto* self = this;
    constexpr int serial = 17, time = 100;
#include "pointer_button.inc"
};

int main() {
  for (int mask = 0; mask < 8; ++mask) {
    Pointer pointer;
    auto& pages = Host::TheHost().app_attached_pages_;
    auto& page = pages[reinterpret_cast<uintptr_t>(&pointer)];
    auto cover = [&](bool covered) {
      page.click_catchers.resize(covered ? 1 : 0, {13.5, 42, 50, 10});
    };
    cover(true);
    assert(!Host::CatchesWaylandClick(&pages, 13.5f, 42));
    assert(!Host::CatchesWaylandClick(&pointer, 63.5f, 42));
    assert(!Host::CatchesWaylandClick(&pointer, 13.5f, 52));
    for (int button : {1, 2, 4}) {
      bool covered = mask & button;
      cover(covered);
      int before = pointer.delivered;
      pointer.Button(button, 1);
      assert(pointer.delivered == before + !covered);
    }
    assert(pointer.pressed == (7 ^ mask));
    for (int button : {4, 1, 2}) {
      bool covered = !(mask & button);
      cover(covered);
      int before = pointer.delivered;
      pointer.Button(button, 0);
      assert(pointer.delivered == before + covered);
    }
    assert(!pointer.pressed);
    assert(pointer.delivered == 2 * pointer.serials);
    pages.clear();
    int before = pointer.delivered;
    pointer.Button(1, 1);
    pointer.Button(1, 0);
    assert(pointer.delivered == before + 2);
  }
  std::cout << "ok\n";
}
