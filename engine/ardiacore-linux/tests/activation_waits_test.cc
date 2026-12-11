#include <cstdio>
#include <functional>
#include <string>
#include <vector>

#include "ardia/linux/ac_linux_activation_waits.h"

namespace {

using ardiacore::linux_app::ActivationWaits;

int failures = 0;

void Expect(bool condition, const char* what) {
  if (condition) return;
  std::printf("FAILED: %s\n", what);
  ++failures;
}

struct Recorder {
  std::vector<std::string> finished;
  std::function<void()> Done(std::string name) {
    return [this, name] { finished.push_back(name); };
  }
};

size_t RunReady(ActivationWaits<std::function<void()>>& waits) {
  std::vector<std::function<void()>> ready = waits.TakeReady();
  for (auto& done : ready) done();
  return ready.size();
}

constexpr uint64_t kWindow = 7;
constexpr uint64_t kOtherWindow = 9;

void ASwitchThatHidesTheOldTabFirstFinishesOnTheShow() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("b", kWindow, {"a"}, recorder.Done("b"));
  waits.NoteOffScreen("a");
  Expect(RunReady(waits) == 0, "the old tab leaving alone finishes nothing");
  Expect(waits.NoteShown("b", kWindow).empty(), "nothing is left to settle once the old tab is off");
  Expect(RunReady(waits) == 1, "the requested tab on screen with the old one off finishes the wait");
  Expect(recorder.finished == std::vector<std::string>{"b"}, "the requested tab's done ran");
  Expect(waits.size() == 0, "the wait is gone");
}

void ASwitchThatShowsTheNewTabFirstWaitsForTheOldOne() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("b", kWindow, {"a"}, recorder.Done("b"));
  std::vector<uint64_t> settle = waits.NoteShown("b", kWindow);
  Expect(settle.size() == 1, "the requested tab on screen beside the old one asks for a settle");
  Expect(RunReady(waits) == 0, "the old tab still on screen holds the wait");
  waits.NoteOffScreen("a");
  Expect(RunReady(waits) == 1, "the old tab going off screen finishes the wait");
  waits.Settle(settle.front());
  Expect(RunReady(waits) == 0, "a late settle finds nothing");
}

void ASplitPartnerThatStaysOnScreenDoesNotHoldTheWait() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("c", kWindow, {"a", "b"}, recorder.Done("c"));
  waits.NoteOffScreen("b");
  std::vector<uint64_t> settle = waits.NoteShown("c", kWindow);
  Expect(settle.size() == 1, "the pane beside it is still on screen");
  Expect(RunReady(waits) == 0, "the wait holds until the pass that showed it ends");
  waits.Settle(settle.front());
  Expect(RunReady(waits) == 1, "after the pass the pane still on screen is kept beside it");
  Expect(recorder.finished == std::vector<std::string>{"c"}, "the requested tab's done ran once");
}

void ASettleBeforeTheRequestedTabIsShownDoesNothing() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("b", kWindow, {"a"}, recorder.Done("b"));
  std::vector<uint64_t> settle = waits.NoteShown("b", kWindow);
  waits.NoteOffScreen("b");
  waits.Settle(settle.front());
  Expect(RunReady(waits) == 0, "a requested tab taken off screen again is not finished by a settle");
  std::vector<uint64_t> again = waits.NoteShown("b", kWindow);
  Expect(again.size() == 1, "putting it back on screen asks for a new settle");
  waits.Settle(again.front());
  Expect(RunReady(waits) == 1, "it finishes after the pass that put it back");
}

void AClosedTabFinishesItsWait() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("b", kWindow, {"a"}, recorder.Done("b"));
  waits.NoteGone("b");
  Expect(RunReady(waits) == 1, "closing the requested tab finishes its wait");
}

void AnOldTabClosedOrMovedAwayCountsAsOffScreen() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("c", kWindow, {"a", "b"}, recorder.Done("c"));
  waits.NoteGone("a");
  waits.NoteShown("b", kOtherWindow);
  waits.NoteShown("c", kWindow);
  Expect(RunReady(waits) == 1, "a closed tab and a tab shown in another window no longer hold the wait");
}

void ARequestedTabShownInAnotherWindowFinishes() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("b", kWindow, {"a"}, recorder.Done("b"));
  Expect(waits.NoteShown("b", kOtherWindow).empty(), "a tab shown in another window does not wait on this one");
  Expect(RunReady(waits) == 1, "the requested tab on screen elsewhere finishes the wait");
}

void ARequestedTabIsNeverItsOwnOldTab() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("b", kWindow, {"b"}, recorder.Done("b"));
  waits.NoteShown("b", kWindow);
  Expect(RunReady(waits) == 1, "the requested tab is left out of the tabs it waits on");
}

void StoppingFinishesEveryWait() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("b", kWindow, {"a"}, recorder.Done("b"));
  waits.Add("d", kOtherWindow, {}, recorder.Done("d"));
  std::vector<std::function<void()>> all = waits.TakeAll();
  for (auto& done : all) done();
  Expect(recorder.finished.size() == 2, "every pending done runs when the host stops");
  Expect(waits.size() == 0, "nothing is left");
}

void TwoRequestsForOneTabBothFinish() {
  Recorder recorder;
  ActivationWaits<std::function<void()>> waits;
  waits.Add("b", kWindow, {"a"}, recorder.Done("first"));
  waits.Add("b", kWindow, {"a"}, recorder.Done("second"));
  waits.NoteOffScreen("a");
  waits.NoteShown("b", kWindow);
  Expect(RunReady(waits) == 2, "both requests for the same tab finish together");
}

}

int main() {
  ASwitchThatHidesTheOldTabFirstFinishesOnTheShow();
  ASwitchThatShowsTheNewTabFirstWaitsForTheOldOne();
  ASplitPartnerThatStaysOnScreenDoesNotHoldTheWait();
  ASettleBeforeTheRequestedTabIsShownDoesNothing();
  AClosedTabFinishesItsWait();
  AnOldTabClosedOrMovedAwayCountsAsOffScreen();
  ARequestedTabShownInAnotherWindowFinishes();
  ARequestedTabIsNeverItsOwnOldTab();
  StoppingFinishesEveryWait();
  TwoRequestsForOneTabBothFinish();
  if (failures) return 1;
  std::printf("ok\n");
  return 0;
}
