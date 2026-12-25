#include <cassert>
#include <string_view>

#include "ardia/linux/ac_linux_mouse_gestures.h"

using ardiacore::linux_app::GestureInput;
using ardiacore::linux_app::GesturePhase;
using ardiacore::linux_app::GesturePoint;
using ardiacore::linux_app::GestureVerdict;
using ardiacore::linux_app::MouseGestureRelay;

namespace {

GestureInput RightPress(bool over_page = true, int modifiers = 0) {
  GestureInput input;
  input.right_pressed = true;
  input.right_held = true;
  input.over_page = over_page;
  input.modifiers = modifiers;
  return input;
}

GestureInput RightDrag() {
  GestureInput input;
  input.right_held = true;
  return input;
}

GestureInput RightRelease() {
  GestureInput input;
  input.right_released = true;
  return input;
}

void OnlyAnUnmodifiedRightPressOverAPageAsksTheApp() {
  MouseGestureRelay relay;
  assert(relay.PhaseFor(RightPress()) == GesturePhase::kDown);
  assert(relay.PhaseFor(RightPress(false)) == GesturePhase::kNone);
  assert(relay.PhaseFor(RightPress(true, ardiacore::linux_app::kGestureModifierShift)) ==
         GesturePhase::kNone);
  assert(relay.PhaseFor(RightPress(true, ardiacore::linux_app::kGestureModifierAlt)) ==
         GesturePhase::kNone);
  assert(relay.PhaseFor(RightPress(true, ardiacore::linux_app::kGestureModifierControl)) ==
         GesturePhase::kNone);
  assert(relay.PhaseFor(RightPress(true, ardiacore::linux_app::kGestureModifierMeta)) ==
         GesturePhase::kNone);
  GestureInput synthesized = RightPress();
  synthesized.synthesized = true;
  assert(relay.PhaseFor(synthesized) == GesturePhase::kNone);
  assert(relay.PhaseFor(RightDrag()) == GesturePhase::kNone);
  assert(relay.PhaseFor(RightRelease()) == GesturePhase::kNone);
}

void AnAcceptedPressWatchesTheButtonUntilItIsReleased() {
  MouseGestureRelay relay;
  assert(relay.Note(GesturePhase::kDown, GestureVerdict::kSwallow) ==
         GestureVerdict::kSwallow);
  assert(relay.watching());
  assert(relay.PhaseFor(RightDrag()) == GesturePhase::kDrag);
  assert(relay.Note(GesturePhase::kDrag, GestureVerdict::kSwallow) ==
         GestureVerdict::kSwallow);
  assert(relay.PhaseFor(RightRelease()) == GesturePhase::kUp);
  assert(relay.Note(GesturePhase::kUp, GestureVerdict::kSwallow) ==
         GestureVerdict::kSwallow);
  assert(!relay.watching());
  assert(relay.PhaseFor(RightRelease()) == GesturePhase::kNone);
}

void APassedPressLeavesTheRestAlone() {
  MouseGestureRelay relay;
  assert(relay.Note(GesturePhase::kDown, GestureVerdict::kPass) ==
         GestureVerdict::kPass);
  assert(!relay.watching());
  assert(relay.PhaseFor(RightDrag()) == GesturePhase::kNone);
  assert(relay.PhaseFor(RightRelease()) == GesturePhase::kNone);
}

void ADragTheAppReleasesStopsTheWatch() {
  MouseGestureRelay relay;
  relay.Note(GesturePhase::kDown, GestureVerdict::kSwallow);
  assert(relay.PhaseFor(RightDrag()) == GesturePhase::kDrag);
  assert(relay.Note(GesturePhase::kDrag, GestureVerdict::kPass) ==
         GestureVerdict::kPass);
  assert(!relay.watching());
  assert(relay.PhaseFor(RightRelease()) == GesturePhase::kNone);
}

void AReplayAnswerNeverLetsTheReleaseThrough() {
  MouseGestureRelay relay;
  relay.Note(GesturePhase::kDown, GestureVerdict::kSwallow);
  assert(relay.Note(GesturePhase::kUp, GestureVerdict::kReplay) ==
         GestureVerdict::kReplay);
  assert(!relay.watching());
  relay.Note(GesturePhase::kDown, GestureVerdict::kSwallow);
  assert(relay.Note(GesturePhase::kUp, GestureVerdict::kPass) ==
         GestureVerdict::kSwallow);
  assert(!relay.watching());
  relay.Note(GesturePhase::kDown, GestureVerdict::kSwallow);
  assert(relay.Note(GesturePhase::kUp, GestureVerdict::kSwallow) ==
         GestureVerdict::kSwallow);
}

void AnotherButtonOrALostReleaseCancelsTheWatch() {
  MouseGestureRelay relay;
  relay.Note(GesturePhase::kDown, GestureVerdict::kSwallow);
  GestureInput left = RightDrag();
  left.other_button_pressed = true;
  assert(relay.PhaseFor(left) == GesturePhase::kCancel);
  assert(relay.Note(GesturePhase::kCancel, GestureVerdict::kSwallow) ==
         GestureVerdict::kPass);
  assert(!relay.watching());
  relay.Note(GesturePhase::kDown, GestureVerdict::kSwallow);
  GestureInput moved = RightDrag();
  moved.right_held = false;
  assert(relay.PhaseFor(moved) == GesturePhase::kCancel);
  assert(relay.Note(GesturePhase::kCancel, GestureVerdict::kSwallow) ==
         GestureVerdict::kPass);
  assert(!relay.watching());
  relay.Note(GesturePhase::kDown, GestureVerdict::kSwallow);
  assert(relay.PhaseFor(RightPress()) == GesturePhase::kCancel);
}

void TheAnswerStringsRoundTrip() {
  using ardiacore::linux_app::ParseGestureVerdict;
  assert(ParseGestureVerdict("swallow") == GestureVerdict::kSwallow);
  assert(ParseGestureVerdict("replay") == GestureVerdict::kReplay);
  assert(ParseGestureVerdict("pass") == GestureVerdict::kPass);
  assert(ParseGestureVerdict("") == GestureVerdict::kPass);
  assert(ParseGestureVerdict("SWALLOW") == GestureVerdict::kPass);
  for (GestureVerdict verdict : {GestureVerdict::kPass, GestureVerdict::kSwallow,
                                 GestureVerdict::kReplay}) {
    assert(ParseGestureVerdict(
               ardiacore::linux_app::GestureVerdictName(verdict)) == verdict);
  }
  assert(std::string_view(ardiacore::linux_app::GesturePhaseName(
             GesturePhase::kDown)) == "down");
  assert(std::string_view(ardiacore::linux_app::GesturePhaseName(
             GesturePhase::kDrag)) == "drag");
  assert(std::string_view(ardiacore::linux_app::GesturePhaseName(
             GesturePhase::kUp)) == "up");
  assert(std::string_view(ardiacore::linux_app::GesturePhaseName(
             GesturePhase::kCancel)) == "cancel");
  assert(std::string_view(ardiacore::linux_app::GesturePhaseName(
             GesturePhase::kNone)) == "none");
}

void PagePointsLandInTheParentWindowsLogicalPixels() {
  using ardiacore::linux_app::ParentWindowPointFromLogical;
  using ardiacore::linux_app::ParentWindowPointFromPixels;
  GesturePoint page{10.5, 4.0};
  GesturePoint same = ParentWindowPointFromPixels(200, 100, 1.0, page);
  assert(same.x == 210.5 && same.y == 104.0);
  GesturePoint doubled = ParentWindowPointFromPixels(200, 100, 2.0, page);
  assert(doubled.x == 110.5 && doubled.y == 54.0);
  GesturePoint fractional = ParentWindowPointFromPixels(300, 150, 1.5, page);
  assert(fractional.x == 210.5 && fractional.y == 104.0);
  GesturePoint broken = ParentWindowPointFromPixels(200, 100, 0.0, page);
  assert(broken.x == 210.5 && broken.y == 104.0);
  GesturePoint logical = ParentWindowPointFromLogical(40.25, 12.5, page);
  assert(logical.x == 50.75 && logical.y == 16.5);
}

}

int main() {
  OnlyAnUnmodifiedRightPressOverAPageAsksTheApp();
  AnAcceptedPressWatchesTheButtonUntilItIsReleased();
  APassedPressLeavesTheRestAlone();
  ADragTheAppReleasesStopsTheWatch();
  AReplayAnswerNeverLetsTheReleaseThrough();
  AnotherButtonOrALostReleaseCancelsTheWatch();
  TheAnswerStringsRoundTrip();
  PagePointsLandInTheParentWindowsLogicalPixels();
  return 0;
}
