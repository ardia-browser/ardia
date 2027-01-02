#include <iostream>
#include <limits>
#include <string_view>

#include "ardia/desktop/ac_desktop_page_area.h"

using ardia::desktop::DesktopPageAreas;
using ardia::desktop::kLongestPageSidePx;
using ardia::desktop::MakeDesktopPageArea;
using ardia::desktop::OnlyPage;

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
  EXPECT(areas.ForHiddenPage(7, "pane", OnlyPage("pane")));
  EXPECT(!areas.ForHiddenPage(7, "a", OnlyPage("pane")));
  areas.Forget(7);
  EXPECT(!areas.Of(7) && areas.Of(8));
  areas.Set(0, *MakeDesktopPageArea(900, 700, 900, 700, {}));
  EXPECT(!areas.Of(0));
}

void TestOnlyANewSizeConcernsEveryPage() {
  DesktopPageAreas areas;
  const auto set = [&](int w, int h, int wd, int hd,
                       std::set<std::string> keep) {
    return areas.Set(7, *MakeDesktopPageArea(w, h, wd, hd, std::move(keep)));
  };
  EXPECT(!set(900, 700, 720, 560, {"a", "b"}));
  EXPECT(set(900, 700, 720, 560, {"a", "b"})->empty());
  EXPECT(set(900, 700, 720, 560, {"b", "c"}) == OnlyPage("a"));
  EXPECT(set(900, 700, 720, 560, {"b", "c", "d"})->empty());
  EXPECT((*set(900, 700, 720, 560, {}) ==
          std::set<std::string>{"b", "c", "d"}));
  EXPECT(!set(901, 700, 720, 560, {}));
  EXPECT(!set(901, 701, 720, 560, {}));
  EXPECT(!set(901, 701, 721, 560, {}));
  EXPECT(!set(901, 701, 721, 561, {}));
  EXPECT(set(901, 701, 721, 561, {})->empty());
  areas.Forget(7);
  EXPECT(!set(901, 701, 721, 561, {}));
}

}

int main() {
  TestOnlyADrawableAreaIsTaken();
  TestEachWindowKeepsItsOwnAreaAndItsKeptTabs();
  TestOnlyANewSizeConcernsEveryPage();
  std::cout << checks << " checks, " << failures << " failures\n";
  return failures == 0 ? 0 : 1;
}
