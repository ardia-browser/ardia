#include "ardia/win/occlusion_policy.h"

#include <cassert>
#include <iostream>
#include <optional>

using ardia_win::occlusion_policy::CanCover;
using ardia_win::occlusion_policy::Cover;
using ardia_win::occlusion_policy::IsCovered;
using ardia_win::occlusion_policy::kRecheckSeconds;
using ardia_win::occlusion_policy::MayBecomeCover;
using ardia_win::occlusion_policy::NoCover;
using ardia_win::occlusion_policy::Recheck;
using ardia_win::occlusion_policy::RecheckAfter;
using ardia_win::occlusion_policy::RecheckOnTimer;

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

void TestOnlyAWindowWhoseLookCanChangeMayCoverLater() {
  for (int bits = 0; bits < 8; ++bits) {
    const NoCover window{.never_covers = (bits & 1) != 0,
                         .sets_opacity = (bits & 2) != 0,
                         .complex_shape = (bits & 4) != 0};
    assert(MayBecomeCover(window) == ((bits & 1) == 0 && bits != 0));
  }
}

void TestACoverThatFadesAndComesBackWithoutAnEventIsNoticed() {
  Cover cover{.visible_and_opaque = true,
              .on_current_desktop = true,
              .may_be_translucent = false,
              .visible_frame_known = true};
  bool covered = false;
  std::optional<int> next;
  const auto calculate = [&](int now) {
    covered = IsCovered(true, true, !CanCover(cover));
    next = RecheckOnTimer(
               covered, !covered && MayBecomeCover({.sets_opacity = true}),
               true, true)
               ? std::optional<int>(now + kRecheckSeconds)
               : std::nullopt;
  };
  calculate(0);
  assert(covered && next == 1);
  calculate(*next);
  assert(covered && next == 2);
  cover.visible_and_opaque = false;
  calculate(*next);
  assert(!covered && next == 3);
  cover.visible_and_opaque = true;
  calculate(*next);
  assert(covered && next == 4);
}

void TestOnlyAPageThatIsOrMayBeCoveredOnAScreenThatShowsIsRechecked() {
  for (std::optional<bool> desktop :
       {std::optional<bool>(), std::optional<bool>(false),
        std::optional<bool>(true)}) {
    for (int bits = 0; bits < 8; ++bits) {
      const bool screen_shows = (bits & 4) != 0;
      assert(RecheckOnTimer((bits & 1) != 0, (bits & 2) != 0, desktop,
                            screen_shows) ==
             ((bits & 3) != 0 && screen_shows && desktop != false));
    }
  }
}

}

int main() {
  TestEveryKindOfWindowAboveAPage();
  TestAWindowNothingIsKnownAboutIsNoCover();
  TestAPageIsCoveredOnlyWhenEverythingIsKnown();
  TestShowHideAndReorderOfTopLevelWindowsAreRechecked();
  TestOnlyAWindowWhoseLookCanChangeMayCoverLater();
  TestACoverThatFadesAndComesBackWithoutAnEventIsNoticed();
  TestOnlyAPageThatIsOrMayBeCoveredOnAScreenThatShowsIsRechecked();
  std::cout << "occlusion_policy_test: all assertions passed\n";
  return 0;
}
