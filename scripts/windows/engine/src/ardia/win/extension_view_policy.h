#ifndef ARDIA_WIN_EXTENSION_VIEW_POLICY_H_
#define ARDIA_WIN_EXTENSION_VIEW_POLICY_H_

#include <algorithm>
#include <cmath>

namespace ardia_win::extension_view_policy {

inline constexpr unsigned kSetFocus = 0x0007;
inline constexpr unsigned kKillFocus = 0x0008;
inline constexpr unsigned kLeftButtonDown = 0x0201;
inline constexpr unsigned kLeftButtonDoubleClick = 0x0203;
inline constexpr unsigned kRightButtonDown = 0x0204;
inline constexpr unsigned kRightButtonDoubleClick = 0x0206;
inline constexpr unsigned kMiddleButtonDown = 0x0207;
inline constexpr unsigned kMiddleButtonDoubleClick = 0x0209;
inline constexpr unsigned kExtraButtonDown = 0x020B;
inline constexpr unsigned kExtraButtonDoubleClick = 0x020D;

inline constexpr int kPopupMinWidth = 25;
inline constexpr int kPopupMaxWidth = 800;
inline constexpr int kWindowEdge = 8;

enum class Step { kNone, kTakeFocus, kActivate, kDeactivate };

inline bool IsButtonDown(unsigned message) {
  switch (message) {
    case kLeftButtonDown:
    case kLeftButtonDoubleClick:
    case kRightButtonDown:
    case kRightButtonDoubleClick:
    case kMiddleButtonDown:
    case kMiddleButtonDoubleClick:
    case kExtraButtonDown:
    case kExtraButtonDoubleClick:
      return true;
    default:
      return false;
  }
}

inline Step StepFor(unsigned message, bool hosted_as_child, bool has_focus) {
  if (!hosted_as_child) {
    return Step::kNone;
  }
  if (message == kSetFocus) {
    return Step::kActivate;
  }
  if (message == kKillFocus) {
    return Step::kDeactivate;
  }
  if (IsButtonDown(message) && !has_focus) {
    return Step::kTakeFocus;
  }
  return Step::kNone;
}

inline int PopupMaxWidth(int client_width_pixels, double scale) {
  if (client_width_pixels <= 0 || !std::isfinite(scale) || scale <= 0) {
    return kPopupMaxWidth;
  }
  const int client_width =
      static_cast<int>(std::floor(client_width_pixels / scale));
  return std::clamp(client_width - 2 * kWindowEdge, kPopupMinWidth,
                    kPopupMaxWidth);
}

}

#endif
