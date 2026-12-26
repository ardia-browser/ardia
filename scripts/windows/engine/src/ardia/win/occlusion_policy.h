#ifndef ARDIA_WIN_OCCLUSION_POLICY_H_
#define ARDIA_WIN_OCCLUSION_POLICY_H_

#include <optional>
#include <set>

namespace ardia_win::occlusion_policy {

struct Cover {
  bool visible_and_opaque = false;
  std::optional<bool> on_current_desktop;
  bool own_process = false;
  bool has_owner = false;
  bool may_be_translucent = true;
  bool visible_frame_known = false;
};

inline bool CanCover(const Cover& window) {
  if (!window.visible_and_opaque || window.on_current_desktop != true ||
      !window.visible_frame_known) {
    return false;
  }
  return window.own_process ? !window.has_owner : !window.may_be_translucent;
}

inline bool IsCovered(bool bounds_known, bool on_screen, bool part_shows) {
  return bounds_known && on_screen && !part_shows;
}

inline constexpr int kRecheckSeconds = 1;

inline bool RecheckOnTimer(bool shown,
                           std::optional<bool> on_current_desktop,
                           bool screen_shows) {
  return shown && on_current_desktop != false && screen_shows;
}

struct WindowEvent {
  bool reorder = false;
  bool is_desktop = false;
  bool is_window_object = false;
  bool is_child = false;
  bool covers_known = false;
};

enum class Recheck { kNever, kIfCoverChanged, kAlways };

inline Recheck RecheckAfter(const WindowEvent& event) {
  if (event.reorder) {
    return event.is_desktop ? Recheck::kAlways : Recheck::kNever;
  }
  if (!event.is_window_object || event.is_child) {
    return Recheck::kNever;
  }
  return event.covers_known ? Recheck::kIfCoverChanged : Recheck::kAlways;
}

template <typename Window>
class Previews {
 public:
  void Shown(Window window) { windows_.insert(window); }
  void Hidden(Window window) { windows_.erase(window); }

  template <typename IsVisible>
  bool AnyOpen(IsVisible is_visible) {
    std::erase_if(windows_, [&](Window window) { return !is_visible(window); });
    return !windows_.empty();
  }

 private:
  std::set<Window> windows_;
};

}

#endif
