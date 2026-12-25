#include "ardia/win/occlusion_policy.h"

#include <cassert>
#include <iostream>
#include <optional>

using ardia_win::occlusion_policy::CanCover;
using ardia_win::occlusion_policy::Cover;
using ardia_win::occlusion_policy::IsCovered;
using ardia_win::occlusion_policy::Recheck;
using ardia_win::occlusion_policy::RecheckAfter;

namespace {

void TestEveryKindOfWindowAboveAPage() {
  int covers = 0;
  for (int bits = 0; bits < 32; ++bits) {
    for (std::optional<bool> desktop :
         {std::optional<bool>(), std::optional<bool>(false),
          std::optional<bool>(true)}) {
      const Cover window{.visible_and_opaque = (bits & 1) != 0,
                         .on_current_desktop = desktop,
                         .own_process = (bits & 2) != 0,
                         .has_owner = (bits & 4) != 0,
                         .may_be_translucent = (bits & 8) != 0,
                         .visible_frame_known = (bits & 16) != 0};
      const bool can_cover = CanCover(window);
      covers += can_cover;
      if (!can_cover) {
        continue;
      }
      assert(window.visible_and_opaque);
      assert(desktop.has_value() && *desktop);
      assert(window.visible_frame_known);
      assert(!(window.own_process && window.has_owner));
      assert(window.own_process || !window.may_be_translucent);
    }
  }
  assert(covers == 4);
}

void TestAWindowNothingIsKnownAboutIsNoCover() {
  assert(!CanCover(Cover{}));
}

void TestAPageIsCoveredOnlyWhenEverythingIsKnown() {
  for (int bits = 0; bits < 8; ++bits) {
    const bool bounds_known = (bits & 1) != 0;
    const bool on_screen = (bits & 2) != 0;
    const bool part_shows = (bits & 4) != 0;
    assert(IsCovered(bounds_known, on_screen, part_shows) == (bits == 3));
  }
}

void TestShowHideAndReorderOfTopLevelWindowsAreRechecked() {
  assert(RecheckAfter({.is_window_object = true, .covers_known = true}) ==
         Recheck::kIfCoverChanged);
  assert(RecheckAfter({.is_window_object = true}) == Recheck::kAlways);
  for (bool covers_known : {false, true}) {
    assert(RecheckAfter({.is_window_object = true,
                         .is_child = true,
                         .covers_known = covers_known}) == Recheck::kNever);
  }
  assert(RecheckAfter({}) == Recheck::kNever);
  for (bool is_window_object : {false, true}) {
    assert(RecheckAfter({.reorder = true,
                         .is_desktop = true,
                         .is_window_object = is_window_object}) ==
           Recheck::kAlways);
    assert(RecheckAfter({.reorder = true,
                         .is_window_object = is_window_object}) ==
           Recheck::kNever);
  }
}

}

int main() {
  TestEveryKindOfWindowAboveAPage();
  TestAWindowNothingIsKnownAboutIsNoCover();
  TestAPageIsCoveredOnlyWhenEverythingIsKnown();
  TestShowHideAndReorderOfTopLevelWindowsAreRechecked();
  std::cout << "occlusion_policy_test: all assertions passed\n";
  return 0;
}
