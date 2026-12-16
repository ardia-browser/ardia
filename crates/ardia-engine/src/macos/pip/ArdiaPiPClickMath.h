#pragma once

#include "ArdiaPiPSeekMath.h"

namespace ardia_pip_click {

struct Press {
  long clickCount;
  bool onHandle;
  bool stashed;
  bool followsVideoClick;
};

enum class Release { Nothing, Unstash, BackToTab };

inline bool OnVideo(const Press& press) { return !press.onHandle && !press.stashed; }

inline bool BacksToTab(const Press& press) {
  return press.clickCount == 2 && press.followsVideoClick && OnVideo(press);
}

inline bool PassesDoubleClick(const Press& press) {
  return press.clickCount > 1 && !press.onHandle && !BacksToTab(press);
}

inline Release ReleaseOf(const Press& press, double travel) {
  if (!ardia_pip_seek::IsClick(travel)) return Release::Nothing;
  if (press.onHandle) return Release::Unstash;
  if (BacksToTab(press)) return Release::BackToTab;
  return Release::Nothing;
}

inline bool LeavesVideoClick(const Press& press, double travel) {
  return press.clickCount == 1 && OnVideo(press) && ardia_pip_seek::IsClick(travel);
}

struct VideoClickMemory {
  long window = 0;
};

inline bool TakeVideoClick(VideoClickMemory& memory, long window) {
  const bool follows = window != 0 && memory.window == window;
  memory.window = 0;
  return follows;
}

inline void NoteRelease(VideoClickMemory& memory, long window, const Press& press, double travel) {
  memory.window = LeavesVideoClick(press, travel) ? window : 0;
}

}
