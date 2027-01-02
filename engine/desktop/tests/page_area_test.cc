#include <iostream>
#include <limits>
#include <string_view>

#include "ardia/desktop/ac_desktop_page_area.h"

using ardia::desktop::DesktopPageAreas;
using ardia::desktop::kLongestPageSidePx;
using ardia::desktop::MakeDesktopPageArea;

namespace {

int failures = 0;
int checks = 0;

void Expect(bool ok, std::string_view what, int line) {
  ++checks;
  if (ok) return;
  ++failures;
  std::cerr << "page_area_test.cc:" << line << ": expected " << what << "\n";
}

#define EXPECT(condition) Expect(static_cast<bool>(condition), #condition, __LINE__)

void TestOnlyADrawableAreaIsTaken() {
  const double nan = std::numeric_limits<double>::quiet_NaN();
  const double inf = std::numeric_limits<double>::infinity();
  EXPECT(MakeDesktopPageArea(1, 1, 1, 1, {}));
  EXPECT(MakeDesktopPageArea(kLongestPageSidePx, 1, 1, 1, {}));
  for (double side : {0.0, 0.5, -5.0, nan, inf, kLongestPageSidePx + 1.0}) {
    EXPECT(!MakeDesktopPageArea(side, 700, 900, 700, {}));
    EXPECT(!MakeDesktopPageArea(900, side, 900, 700, {}));
    EXPECT(!MakeDesktopPageArea(900, 700, side, 700, {}));
    EXPECT(!MakeDesktopPageArea(900, 700, 900, side, {}));
  }
}

void TestEachWindowKeepsItsOwnAreaAndItsKeptTabs() {
  DesktopPageAreas areas;
  EXPECT(!areas.Of(7) && !areas.ForHiddenPage(7, "a"));
  areas.Set(7, *MakeDesktopPageArea(900, 700, 900, 700, {"pane"}));
  areas.Set(8, *MakeDesktopPageArea(500, 400, 500, 400, {}));
  EXPECT(areas.ForHiddenPage(7, "a")->width_px == 900);
  EXPECT(areas.ForHiddenPage(7, "")->width_px == 900);
  EXPECT(!areas.ForHiddenPage(7, "pane"));
  EXPECT(areas.ForHiddenPage(8, "pane")->width_px == 500);
  areas.Set(7, *MakeDesktopPageArea(901, 700, 901, 700, {}));
  EXPECT(areas.ForHiddenPage(7, "pane")->width_px == 901);
  areas.Forget(7);
  EXPECT(!areas.Of(7) && areas.Of(8));
  areas.Set(0, *MakeDesktopPageArea(900, 700, 900, 700, {}));
  EXPECT(!areas.Of(0));
}

}

int main() {
  TestOnlyADrawableAreaIsTaken();
  TestEachWindowKeepsItsOwnAreaAndItsKeptTabs();
  std::cout << checks << " checks, " << failures << " failures\n";
  return failures == 0 ? 0 : 1;
}
