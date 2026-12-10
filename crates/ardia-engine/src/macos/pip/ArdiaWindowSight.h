#pragma once

namespace ardia_window_sight {

struct Facts {
  bool visible = false;
  bool miniaturized = false;
  bool background = false;
  bool occlusionVisible = false;
  bool nativeFullScreen = false;
  bool onActiveSpace = false;
};

inline bool Seen(const Facts &facts) {
  if (!facts.visible || facts.miniaturized) return false;
  if (facts.background || facts.occlusionVisible) return true;
  return facts.nativeFullScreen && facts.onActiveSpace;
}

}
