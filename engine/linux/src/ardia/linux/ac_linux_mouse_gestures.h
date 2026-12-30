#ifndef ARDIA_LINUX_AC_LINUX_MOUSE_GESTURES_H_
#define ARDIA_LINUX_AC_LINUX_MOUSE_GESTURES_H_

#include <string_view>

namespace ardiacore::linux_app {

inline constexpr int kGestureModifierShift = 1;
inline constexpr int kGestureModifierAlt = 2;
inline constexpr int kGestureModifierControl = 4;
inline constexpr int kGestureModifierMeta = 8;
inline constexpr int kGestureModifierAll =
    kGestureModifierShift | kGestureModifierAlt | kGestureModifierControl |
    kGestureModifierMeta;

enum class GesturePhase { kNone, kDown, kDrag, kUp, kCancel };

enum class GestureVerdict { kPass, kSwallow, kReplay };

constexpr const char* GesturePhaseName(GesturePhase phase) {
  switch (phase) {
    case GesturePhase::kDown:
      return "down";
    case GesturePhase::kDrag:
      return "drag";
    case GesturePhase::kUp:
      return "up";
    case GesturePhase::kCancel:
      return "cancel";
    default:
      return "none";
  }
}

constexpr GestureVerdict ParseGestureVerdict(std::string_view text) {
  if (text == "swallow") return GestureVerdict::kSwallow;
  if (text == "replay") return GestureVerdict::kReplay;
  return GestureVerdict::kPass;
}

constexpr const char* GestureVerdictName(GestureVerdict verdict) {
  switch (verdict) {
    case GestureVerdict::kSwallow:
      return "swallow";
    case GestureVerdict::kReplay:
      return "replay";
    default:
      return "pass";
  }
}

constexpr bool GestureModifiersAllow(int modifiers) {
  return (modifiers & kGestureModifierAll) == 0;
}

struct GestureInput {
  bool synthesized = false;
  bool right_pressed = false;
  bool right_released = false;
  bool right_held = false;
  bool other_button_pressed = false;
  bool over_page = false;
  int modifiers = 0;
};

class MouseGestureRelay {
 public:
  bool watching() const { return watching_; }

  void Forget() { watching_ = false; }

  GesturePhase PhaseFor(const GestureInput& input) const {
    if (input.synthesized) return GesturePhase::kNone;
    if (!watching_) {
      if (!input.right_pressed || !input.over_page ||
          !GestureModifiersAllow(input.modifiers)) {
        return GesturePhase::kNone;
      }
      return GesturePhase::kDown;
    }
    if (input.other_button_pressed || input.right_pressed) {
      return GesturePhase::kCancel;
    }
    if (input.right_released) return GesturePhase::kUp;
    if (!input.right_held) return GesturePhase::kCancel;
    return GesturePhase::kDrag;
  }

  GestureVerdict Note(GesturePhase phase, GestureVerdict answer) {
    switch (phase) {
      case GesturePhase::kDown:
        if (answer != GestureVerdict::kSwallow) {
          watching_ = false;
          return GestureVerdict::kPass;
        }
        watching_ = true;
        return GestureVerdict::kSwallow;
      case GesturePhase::kDrag:
        if (answer == GestureVerdict::kPass) {
          watching_ = false;
          return GestureVerdict::kPass;
        }
        return GestureVerdict::kSwallow;
      case GesturePhase::kUp:
        watching_ = false;
        return answer == GestureVerdict::kReplay ? GestureVerdict::kReplay
                                                 : GestureVerdict::kSwallow;
      case GesturePhase::kCancel:
        watching_ = false;
        return GestureVerdict::kPass;
      default:
        return GestureVerdict::kPass;
    }
  }

 private:
  bool watching_ = false;
};

struct GesturePoint {
  double x = 0;
  double y = 0;
};

inline GesturePoint ParentWindowPointFromPixels(int left,
                                                int top,
                                                double device_scale,
                                                GesturePoint page_point) {
  const double scale =
      device_scale > 0.0 && device_scale != 1.0 ? device_scale : 1.0;
  return {static_cast<double>(left) / scale + page_point.x,
          static_cast<double>(top) / scale + page_point.y};
}

inline GesturePoint ParentWindowPointFromLogical(double left,
                                                 double top,
                                                 GesturePoint page_point) {
  return {left + page_point.x, top + page_point.y};
}

}

#endif
