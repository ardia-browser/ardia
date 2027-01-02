// Copyright 2026 Ardia. Apache-2.0.

#ifndef CHROME_BROWSER_ARDIA_PIP_AC_PIP_LINUX_LAYOUT_H_
#define CHROME_BROWSER_ARDIA_PIP_AC_PIP_LINUX_LAYOUT_H_

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <string>

namespace ardia_pip_linux {

inline constexpr int kMargin = 12;
inline constexpr int kTopClearance = 44;
inline constexpr int kProgressBottomMargin = 9;
inline constexpr int kProgressHeight = 5;
inline constexpr int kProgressSlopY = 6;
inline constexpr int kRowHeight = 28;
inline constexpr int kRowGapAboveProgress = 2;
inline constexpr int kMuteButtonWidth = 28;
inline constexpr int kVolumeStepButtonWidth = 24;
inline constexpr int kVolumeLabelWidth = 36;
inline constexpr int kControlGap = 2;
inline constexpr int kTimeVolumeGap = 8;
inline constexpr int kMinTimeWidth = 56;

inline constexpr double kVolumeStep = 0.05;
inline constexpr int kWheelNotchDelta = 120;
inline constexpr float kSmoothWheelStep = 120.0f;
inline constexpr float kTouchScrollStep = 40.0f;
inline constexpr float kScrollTurnThreshold = 10.0f;
inline constexpr int64_t kScrollIdleResetMs = 200;

struct Box {
  int x = 0;
  int y = 0;
  int width = 0;
  int height = 0;

  int right() const { return x + width; }
  int bottom() const { return y + height; }
  bool empty() const { return width <= 0 || height <= 0; }

  bool Contains(int px, int py) const {
    return !empty() && px >= x && px < right() && py >= y && py < bottom();
  }

  bool Intersects(const Box& other) const {
    return !empty() && !other.empty() && x < other.right() &&
           other.x < right() && y < other.bottom() && other.y < bottom();
  }
};

struct Layout {
  Box time_label;
  Box mute;
  Box volume_down;
  Box volume_label;
  Box volume_up;
  bool shows_time = false;
  bool shows_mute = false;
  bool shows_volume = false;
};

inline Layout LayoutFor(int width,
                        int height,
                        bool live,
                        bool has_duration,
                        bool has_volume) {
  Layout layout;
  const bool shows_progress = !live && has_duration;
  const int row_y = shows_progress
                        ? height - kProgressBottomMargin - kProgressHeight -
                              kProgressSlopY - kRowGapAboveProgress - kRowHeight
                        : height - kMargin - kRowHeight;
  if (width <= 2 * kMargin || row_y < kTopClearance) {
    return layout;
  }

  const int right = width - kMargin;
  const int available = width - 2 * kMargin;
  const int full_volume_width = kMuteButtonWidth + kControlGap +
                                kVolumeStepButtonWidth + kControlGap +
                                kVolumeLabelWidth + kControlGap +
                                kVolumeStepButtonWidth;

  int cluster_left = right;
  if (has_volume && available >= full_volume_width) {
    const int up_x = right - kVolumeStepButtonWidth;
    const int label_x = up_x - kControlGap - kVolumeLabelWidth;
    const int down_x = label_x - kControlGap - kVolumeStepButtonWidth;
    const int mute_x = down_x - kControlGap - kMuteButtonWidth;
    layout.mute = {mute_x, row_y, kMuteButtonWidth, kRowHeight};
    layout.volume_down = {down_x, row_y, kVolumeStepButtonWidth, kRowHeight};
    layout.volume_label = {label_x, row_y, kVolumeLabelWidth, kRowHeight};
    layout.volume_up = {up_x, row_y, kVolumeStepButtonWidth, kRowHeight};
    layout.shows_mute = true;
    layout.shows_volume = true;
    cluster_left = mute_x;
  } else if (available >= kMuteButtonWidth) {
    const int mute_x = right - kMuteButtonWidth;
    layout.mute = {mute_x, row_y, kMuteButtonWidth, kRowHeight};
    layout.shows_mute = true;
    cluster_left = mute_x;
  }

  const int time_right =
      layout.shows_mute ? cluster_left - kTimeVolumeGap : right;
  const int time_width = time_right - kMargin;
  if (shows_progress && time_width >= kMinTimeWidth) {
    layout.time_label = {kMargin, row_y, time_width, kRowHeight};
    layout.shows_time = true;
  }

  return layout;
}

inline std::string FormatClock(double seconds) {
  if (!std::isfinite(seconds) || seconds < 0) {
    seconds = 0;
  }
  const int64_t whole = static_cast<int64_t>(std::floor(seconds));
  const int64_t hours = whole / 3600;
  const int64_t minutes = (whole / 60) % 60;
  const int64_t secs = whole % 60;
  auto pad = [](int64_t value) {
    return (value < 10 ? "0" : "") + std::to_string(value);
  };
  if (hours > 0) {
    return std::to_string(hours) + ":" + pad(minutes) + ":" + pad(secs);
  }
  return std::to_string(minutes) + ":" + pad(secs);
}

inline std::string FormatElapsedTotal(double elapsed_seconds,
                                      double duration_seconds) {
  if (!std::isfinite(duration_seconds) || duration_seconds <= 0) {
    return std::string();
  }
  const double clamped_elapsed =
      std::isfinite(elapsed_seconds)
          ? std::clamp(elapsed_seconds, 0.0, duration_seconds)
          : 0.0;
  return FormatClock(clamped_elapsed) + " / " + FormatClock(duration_seconds);
}

inline double ClampVolume(double volume) {
  if (!std::isfinite(volume)) {
    return 0.0;
  }
  return std::round(std::clamp(volume, 0.0, 1.0) * 100.0) / 100.0;
}

inline int VolumePercent(double volume, bool muted) {
  if (muted) {
    return 0;
  }
  return static_cast<int>(std::lround(ClampVolume(volume) * 100.0));
}

inline std::string FormatVolumePercent(double volume, bool muted) {
  return std::to_string(VolumePercent(volume, muted)) + "%";
}

inline double StepVolume(double current_volume, bool muted, int steps) {
  const double base = muted ? 0.0 : ClampVolume(current_volume);
  return ClampVolume(base + steps * kVolumeStep);
}

class VolumeWheelAccumulator {
 public:
  void Reset() {
    heading_ = 0;
    travel_ = 0.0f;
    turn_ = 0.0f;
    has_last_ = false;
    last_ms_ = 0;
  }

  int OnWheel(float y_offset,
              bool discrete,
              int64_t timestamp_ms,
              float step_px = kSmoothWheelStep) {
    if (!std::isfinite(y_offset) || y_offset == 0.0f ||
        !std::isfinite(step_px) || step_px <= 0.0f) {
      return 0;
    }
    if (has_last_ && timestamp_ms - last_ms_ > kScrollIdleResetMs) {
      heading_ = 0;
      travel_ = 0.0f;
      turn_ = 0.0f;
    }
    has_last_ = true;
    last_ms_ = timestamp_ms;

    const int dir = y_offset > 0.0f ? 1 : -1;
    if (discrete) {
      heading_ = dir;
      travel_ = 0.0f;
      turn_ = 0.0f;
      const int notches =
          static_cast<int>(std::lround(std::fabs(y_offset) / kWheelNotchDelta));
      return dir * std::max(1, notches);
    }

    if (dir == heading_) {
      turn_ = 0.0f;
      travel_ += y_offset;
      const int steps = static_cast<int>(travel_ / step_px);
      if (steps == 0) {
        return 0;
      }
      travel_ -= steps * step_px;
      return steps;
    }

    turn_ = (turn_ * dir > 0.0f) ? (turn_ + y_offset) : y_offset;
    if (std::fabs(turn_) < kScrollTurnThreshold) {
      return 0;
    }
    heading_ = dir;
    travel_ = 0.0f;
    turn_ = 0.0f;
    return dir;
  }

 private:
  int heading_ = 0;
  float travel_ = 0.0f;
  float turn_ = 0.0f;
  bool has_last_ = false;
  int64_t last_ms_ = 0;
};

}

#endif
