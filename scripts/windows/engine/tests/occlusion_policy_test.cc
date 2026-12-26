#include "ardia/win/occlusion_policy.h"

#include <cassert>
#include <iostream>
#include <optional>
#include <set>

using ardia_win::occlusion_policy::CanCover;
using ardia_win::occlusion_policy::Cover;
using ardia_win::occlusion_policy::IsCovered;
using ardia_win::occlusion_policy::kRecheckSeconds;
using ardia_win::occlusion_policy::Previews;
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

void TestACoverThatFadesOrMovesWithoutAnEventIsNoticed() {
  Cover cover{.visible_and_opaque = false,
              .on_current_desktop = true,
              .may_be_translucent = false,
              .visible_frame_known = true};
  bool over_page = false;
  bool covered = false;
  std::optional<int> next = 0;
  const auto look = [&] {
    assert(next.has_value());
    covered = IsCovered(true, true, !(over_page && CanCover(cover)));
    next = RecheckOnTimer(true, true, true)
               ? std::optional<int>(*next + kRecheckSeconds)
               : std::nullopt;
  };
  look();
  assert(!covered && next == 1);
  over_page = true;
  look();
  assert(!covered && next == 2);
  cover.visible_and_opaque = true;
  look();
  assert(covered && next == 3);
  cover.visible_and_opaque = false;
  look();
  assert(!covered && next == 4);
  cover.visible_and_opaque = true;
  look();
  assert(covered && next == 5);
}

void TestOnlyAShownPageOnAScreenThatShowsIsRechecked() {
  for (std::optional<bool> desktop :
       {std::optional<bool>(), std::optional<bool>(false),
        std::optional<bool>(true)}) {
    for (int bits = 0; bits < 4; ++bits) {
      assert(RecheckOnTimer((bits & 1) != 0, desktop, (bits & 2) != 0) ==
             (bits == 3 && desktop != false));
    }
  }
}

void ExercisePreviews(Previews<int> previews, std::set<int> on_screen, int steps) {
  auto look = previews;
  assert(look.AnyOpen([&](int window) { return on_screen.contains(window); }) ==
         !on_screen.empty());
  if (steps == 0) {
    return;
  }
  ExercisePreviews(look, on_screen, steps - 1);
  for (int window : {1, 2}) {
    auto after = previews;
    auto left = on_screen;
    if (left.erase(window)) {
      ExercisePreviews(after, left, steps - 1);
      after.Hidden(window);
    } else {
      after.Shown(window);
      left.insert(window);
    }
    ExercisePreviews(after, left, steps - 1);
  }
}

void TestPagesDrawAsLongAsAnyPreviewIsOpen() {
  ExercisePreviews({}, {}, 7);
  Previews<int> hidden;
  hidden.Shown(1);
  hidden.Hidden(1);
  assert(!hidden.AnyOpen([](int) { return true; }));
}

}

int main() {
  TestEveryKindOfWindowAboveAPage();
  TestAWindowNothingIsKnownAboutIsNoCover();
  TestAPageIsCoveredOnlyWhenEverythingIsKnown();
  TestShowHideAndReorderOfTopLevelWindowsAreRechecked();
  TestACoverThatFadesOrMovesWithoutAnEventIsNoticed();
  TestOnlyAShownPageOnAScreenThatShowsIsRechecked();
  TestPagesDrawAsLongAsAnyPreviewIsOpen();
  std::cout << "occlusion_policy_test: all assertions passed\n";
  return 0;
}
