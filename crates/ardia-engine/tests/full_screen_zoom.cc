#include "ACFullScreenZoomMath.h"

#include <cassert>
#include <cmath>
#include <limits>

using namespace ardia_full_screen_zoom;

static bool Near(const Box &a, const Box &b) {
  return std::abs(a.x - b.x) < 0.01 && std::abs(a.y - b.y) < 0.01 && std::abs(a.width - b.width) < 0.01 && std::abs(a.height - b.height) < 0.01;
}

int main() {
  const Box display{-1920, 100, 1920, 1200};
  assert(Near(Fitted(640, 360, display), {-1920, 160, 1920, 1080}));
  assert(Near(Fitted(300, 600, display), {-1260, 100, 600, 1200}));
  assert(Near(Fitted(0, 600, display), display));
  assert(Near(Fitted(std::numeric_limits<double>::quiet_NaN(), 600, display), display));

  const Box page{100, 200, 1000, 800};
  assert(Near(ElementInPage({50, 100, 640, 360}, 1000, page), {150, 540, 640, 360}));
  assert(Near(ElementInPage({25, 50, 320, 180}, 500, page), {150, 540, 640, 360}));
  assert(Near(ElementInPage({0, -160, 640, 360}, 1000, page), {100, 800, 640, 200}));
  assert(Near(ElementInPage({0, 900, 640, 360}, 1000, page), page));
  assert(Near(ElementInPage({0, 0, 20, 20}, 1000, page), page));
  assert(Near(ElementInPage({0, 0, 640, 360}, 0, page), page));
  assert(Near(ElementInPage({std::numeric_limits<double>::infinity(), 0, 640, 360}, 1000, page), page));

  assert(Near(UnitPart({350, 200, 500, 400}, page), {0.25, 0, 0.5, 0.5}));
  assert(Near(UnitPart(page, page), {0, 0, 1, 1}));
  assert(Near(UnitPart(page, {0, 0, 0, 0}), {0, 0, 1, 1}));
}
