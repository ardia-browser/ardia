#ifndef ARDIA_DESKTOP_AC_DESKTOP_PAGE_AREA_H_
#define ARDIA_DESKTOP_AC_DESKTOP_PAGE_AREA_H_

#include <cmath>
#include <cstdint>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <utility>

namespace ardia::desktop {

inline constexpr int kLongestPageSidePx = 32767;

struct DesktopPageArea {
  int width_px = 0;
  int height_px = 0;
  int width_dip = 0;
  int height_dip = 0;
  std::set<std::string> keep;
};

inline std::optional<DesktopPageArea> MakeDesktopPageArea(
    double width,
    double height,
    double width_dip,
    double height_dip,
    std::set<std::string> keep) {
  const auto side = [](double value) {
    return std::isfinite(value) && value >= 1.0 && value <= kLongestPageSidePx;
  };
  if (!side(width) || !side(height) || !side(width_dip) || !side(height_dip)) {
    return std::nullopt;
  }
  DesktopPageArea area;
  area.width_px = static_cast<int>(std::lround(width));
  area.height_px = static_cast<int>(std::lround(height));
  area.width_dip = static_cast<int>(std::lround(width_dip));
  area.height_dip = static_cast<int>(std::lround(height_dip));
  area.keep = std::move(keep);
  return area;
}

class DesktopPageAreas {
 public:
  void Set(uint64_t window, DesktopPageArea area) {
    areas_[window] = std::move(area);
  }

  void Forget(uint64_t window) { areas_.erase(window); }

  const DesktopPageArea* Of(uint64_t window) const {
    auto found = areas_.find(window);
    return window == 0 || found == areas_.end() ? nullptr : &found->second;
  }

  const DesktopPageArea* ForHiddenPage(uint64_t window,
                                       const std::string& key) const {
    const DesktopPageArea* area = Of(window);
    return area && !area->keep.contains(key) ? area : nullptr;
  }

 private:
  std::map<uint64_t, DesktopPageArea> areas_;
};

}

#endif
