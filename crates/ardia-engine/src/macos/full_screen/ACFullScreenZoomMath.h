#pragma once

#include <algorithm>
#include <cmath>

namespace ardia_full_screen_zoom {

struct Box {
  double x = 0, y = 0, width = 0, height = 0;
  double maxX() const { return x + width; }
  double maxY() const { return y + height; }
};

constexpr double kSmallestSide = 48;

inline bool Usable(const Box &rect) {
  return std::isfinite(rect.x) && std::isfinite(rect.y) && std::isfinite(rect.width) && std::isfinite(rect.height) &&
         rect.width >= kSmallestSide && rect.height >= kSmallestSide;
}

inline Box Clipped(const Box &rect, const Box &bounds) {
  const double x = std::max(rect.x, bounds.x), y = std::max(rect.y, bounds.y);
  return {x, y, std::max(0.0, std::min(rect.maxX(), bounds.maxX()) - x), std::max(0.0, std::min(rect.maxY(), bounds.maxY()) - y)};
}

inline Box Fitted(double width, double height, const Box &bounds) {
  if (!(width > 0) || !(height > 0)) return bounds;
  const double scale = std::min(bounds.width / width, bounds.height / height);
  const double w = width * scale, h = height * scale;
  return {bounds.x + (bounds.width - w) / 2, bounds.y + (bounds.height - h) / 2, w, h};
}

inline Box UnitPart(const Box &part, const Box &whole) {
  if (!(whole.width > 0) || !(whole.height > 0)) return {0, 0, 1, 1};
  return {(part.x - whole.x) / whole.width, (part.y - whole.y) / whole.height, part.width / whole.width, part.height / whole.height};
}

inline Box ElementInPage(const Box &css, double viewportWidth, const Box &page) {
  if (!(viewportWidth > 0) || !std::isfinite(viewportWidth)) return page;
  const double scale = page.width / viewportWidth;
  const Box placed = Clipped({page.x + css.x * scale, page.maxY() - (css.y + css.height) * scale, css.width * scale, css.height * scale}, page);
  return Usable(placed) ? placed : page;
}

}
