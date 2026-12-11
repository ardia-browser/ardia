#include <cstdlib>
#include <iostream>
#include <map>
#include <set>
#include <string_view>
#include <vector>

#include "ardia/desktop/ac_desktop_extension_windows_policy.h"

namespace windows = ardia::desktop_extension_windows;
using windows::Change;
using windows::Event;
using windows::HostedTab;
using windows::Membership;
using windows::Snapshot;
using windows::WindowKey;
using windows::kNoTab;
using windows::kNoWindow;

namespace {

int failures = 0;
int checks = 0;

void Expect(bool ok, std::string_view what, int line) {
  ++checks;
  if (ok) return;
  ++failures;
  std::cerr << "extension_windows_test.cc:" << line << ": expected " << what << "\n";
}

#define EXPECT(condition) Expect((condition), #condition, __LINE__)

using Placed = std::map<WindowKey, std::vector<int>>;

void UnlistedTabsFollowTheirParentInCreationOrder() {
  Membership membership;
  const Placed placed = membership.Place({{.tab = 30, .parent = 7, .profile = 1},
                                          {.tab = 10, .parent = 7, .profile = 1},
                                          {.tab = 20, .parent = 8, .profile = 1},
                                          {.tab = 40, .parent = 0, .profile = 1}});
  EXPECT((placed == Placed{{{7, 1}, {10, 30}}, {{8, 1}, {20}}}));
}

void AListOrdersItsTabsAndNewTabsGoAfterIt() {
  Membership membership;
  membership.SetList(7, {30, 10, 99});
  const Placed placed = membership.Place({{.tab = 10, .parent = 7, .profile = 1},
                                          {.tab = 30, .parent = 7, .profile = 1},
                                          {.tab = 50, .parent = 7, .profile = 1},
                                          {.tab = 45, .parent = 7, .profile = 1}});
  EXPECT((placed == Placed{{{7, 1}, {30, 10, 45, 50}}}));
}

void TheLastListNamingATabWinsOverItsParent() {
  Membership membership;
  membership.SetList(7, {10, 20});
  membership.SetList(8, {20});
  Placed placed = membership.Place({{.tab = 10, .parent = 7, .profile = 1},
                                    {.tab = 20, .parent = 7, .profile = 1}});
  EXPECT((placed == Placed{{{7, 1}, {10}}, {{8, 1}, {20}}}));
  membership.SetList(8, {});
  placed = membership.Place({{.tab = 10, .parent = 7, .profile = 1},
                             {.tab = 20, .parent = 7, .profile = 1}});
  EXPECT((placed == Placed{{{7, 1}, {10, 20}}}));
  membership.SetList(8, {20});
  membership.Forget(8);
  placed = membership.Place({{.tab = 10, .parent = 7, .profile = 1},
                             {.tab = 20, .parent = 8, .profile = 1}});
  EXPECT((placed == Placed{{{7, 1}, {10}}, {{8, 1}, {20}}}));
}

void ProfilesSplitAnAppWindowKeepingTheListOrder() {
  Membership membership;
  membership.SetList(7, {4, 1, 3, 2});
  const Placed placed = membership.Place({{.tab = 1, .parent = 7, .profile = 1},
                                          {.tab = 2, .parent = 7, .profile = 2},
                                          {.tab = 3, .parent = 7, .profile = 1},
                                          {.tab = 4, .parent = 7, .profile = 2}});
  EXPECT((placed == Placed{{{7, 1}, {1, 3}}, {{7, 2}, {4, 2}}}));
}

void DuplicatesInAListCountOnce() {
  Membership membership;
  membership.SetList(7, {1, 1, 2, kNoTab});
  const Placed placed = membership.Place({{.tab = 1, .parent = 7, .profile = 1},
                                          {.tab = 2, .parent = 7, .profile = 1}});
  EXPECT((placed == Placed{{{7, 1}, {1, 2}}}));
}

void TheShownTabIsActiveElseTheFirst() {
  EXPECT(windows::ChooseActive({1, 2, 3}, {}) == 1);
  EXPECT(windows::ChooseActive({1, 2, 3}, {3}) == 3);
  EXPECT(windows::ChooseActive({1, 2, 3}, {2, 9}) == 2);
  EXPECT(windows::ChooseActive({1, 2, 3}, {3, 2}) == 2);
  EXPECT(windows::ChooseActive({}, {3}) == kNoTab);
}

Snapshot One(int window, std::vector<int> tabs, int active, int focused = kNoWindow) {
  Snapshot snapshot;
  snapshot.windows.push_back({.id = window, .tabs = std::move(tabs), .active = active});
  snapshot.focused = focused;
  return snapshot;
}

void NothingChangedSaysNothing() {
  EXPECT(windows::Diff(One(5, {1, 2}, 1, 5), One(5, {1, 2}, 1, 5)).empty());
}

void ANewWindowComesFirstAndItsActiveTabIsAnnounced() {
  const std::vector<Event> events = windows::Diff(Snapshot{}, One(5, {1}, 1, 5));
  EXPECT((events == std::vector<Event>{
              {.change = Change::kWindowCreated, .window = 5},
              {.change = Change::kActivated, .window = 5, .tab = 1},
              {.change = Change::kHighlighted, .window = 5, .tab = 1},
              {.change = Change::kFocusChanged, .window = 5}}));
}

void CreatedAndClosedTabsMoveNothing() {
  EXPECT(windows::Diff(One(5, {1, 2, 3}, 1), One(5, {9, 1, 3, 8}, 1)).empty());
}

void ActivationCarriesThePreviousTabWhileItIsOpen() {
  std::vector<Event> events = windows::Diff(One(5, {1, 2}, 1), One(5, {1, 2}, 2));
  EXPECT((events == std::vector<Event>{
              {.change = Change::kActivated, .window = 5, .tab = 2, .previous_tab = 1},
              {.change = Change::kHighlighted, .window = 5, .tab = 2}}));
  events = windows::Diff(One(5, {1, 2}, 1), One(5, {2}, 2));
  EXPECT((events == std::vector<Event>{
              {.change = Change::kActivated, .window = 5, .tab = 2},
              {.change = Change::kHighlighted, .window = 5, .tab = 2}}));
}

void AReorderMovesOnlyTheDraggedTab() {
  std::vector<Event> events = windows::Diff(One(5, {1, 2, 3, 4}, 1), One(5, {1, 3, 4, 2}, 1));
  EXPECT((events == std::vector<Event>{
              {.change = Change::kMoved, .window = 5, .tab = 2, .index = 1, .to_index = 3}}));
  events = windows::Diff(One(5, {1, 2, 3, 4}, 1), One(5, {4, 1, 2, 3}, 1));
  EXPECT((events == std::vector<Event>{
              {.change = Change::kMoved, .window = 5, .tab = 4, .index = 3, .to_index = 0}}));
}

void AMoveAcrossWindowsDetachesThenAttachesOnce() {
  Snapshot before;
  before.windows = {{.id = 5, .tabs = {1, 2}, .active = 2}, {.id = 6, .tabs = {3}, .active = 3}};
  before.focused = 5;
  Snapshot after;
  after.windows = {{.id = 5, .tabs = {1}, .active = 1}, {.id = 6, .tabs = {3, 2}, .active = 2}};
  after.focused = 6;
  const std::vector<Event> events = windows::Diff(before, after);
  EXPECT((events == std::vector<Event>{
              {.change = Change::kDetached, .window = 5, .tab = 2, .index = 1},
              {.change = Change::kAttached, .window = 6, .tab = 2, .index = 1},
              {.change = Change::kActivated, .window = 5, .tab = 1, .previous_tab = 2},
              {.change = Change::kHighlighted, .window = 5, .tab = 1},
              {.change = Change::kActivated, .window = 6, .tab = 2, .previous_tab = 3},
              {.change = Change::kHighlighted, .window = 6, .tab = 2},
              {.change = Change::kFocusChanged, .window = 6}}));
}

void MovingTheLastTabOutRemovesTheWindowAfterTheTabEvents() {
  Snapshot before;
  before.windows = {{.id = 5, .tabs = {1}, .active = 1}, {.id = 6, .tabs = {3}, .active = 3}};
  before.focused = 5;
  const std::vector<Event> events = windows::Diff(before, One(6, {3, 1}, 3, 6));
  EXPECT((events == std::vector<Event>{
              {.change = Change::kDetached, .window = 5, .tab = 1, .index = 0},
              {.change = Change::kAttached, .window = 6, .tab = 1, .index = 1},
              {.change = Change::kWindowRemoved, .window = 5},
              {.change = Change::kFocusChanged, .window = 6}}));
}

void LosingFocusEverywhereSaysNone() {
  const std::vector<Event> events = windows::Diff(One(5, {1}, 1, 5), One(5, {1}, 1));
  EXPECT((events == std::vector<Event>{{.change = Change::kFocusChanged, .window = kNoWindow}}));
}

void ATabArrivingFromOutsideIsAttached() {
  const std::vector<Event> events = windows::Diff(One(5, {1}, 1), One(5, {1, 7}, 1), {7});
  EXPECT((events == std::vector<Event>{
              {.change = Change::kAttached, .window = 5, .tab = 7, .index = 1}}));
}

void AMoveIndexNamesTheTabItLandsBefore() {
  EXPECT(windows::BeforeTab({1, 2, 3, 4}, {4}, 0) == 1);
  EXPECT(windows::BeforeTab({1, 2, 3, 4}, {1}, 2) == 4);
  EXPECT(windows::BeforeTab({1, 2, 3, 4}, {1}, 3) == kNoTab);
  EXPECT(windows::BeforeTab({1, 2, 3, 4}, {2, 3}, 1) == 4);
  EXPECT(windows::BeforeTab({1, 2}, {9, 8}, 1) == 2);
  EXPECT(windows::BeforeTab({1, 2}, {9}, -1) == kNoTab);
  EXPECT(windows::BeforeTab({}, {9}, 0) == kNoTab);
}

void TheIncreasingRunIsTheLongest() {
  const std::vector<size_t> run = windows::LongestIncreasingRun({3, 0, 1, 4, 2});
  EXPECT((run == std::vector<size_t>{1, 2, 4}));
  EXPECT(windows::LongestIncreasingRun({}).empty());
  EXPECT((windows::LongestIncreasingRun({2, 1, 0}).size() == 1));
}

}

int main() {
  UnlistedTabsFollowTheirParentInCreationOrder();
  AListOrdersItsTabsAndNewTabsGoAfterIt();
  TheLastListNamingATabWinsOverItsParent();
  ProfilesSplitAnAppWindowKeepingTheListOrder();
  DuplicatesInAListCountOnce();
  TheShownTabIsActiveElseTheFirst();
  NothingChangedSaysNothing();
  ANewWindowComesFirstAndItsActiveTabIsAnnounced();
  CreatedAndClosedTabsMoveNothing();
  ActivationCarriesThePreviousTabWhileItIsOpen();
  AReorderMovesOnlyTheDraggedTab();
  AMoveAcrossWindowsDetachesThenAttachesOnce();
  MovingTheLastTabOutRemovesTheWindowAfterTheTabEvents();
  LosingFocusEverywhereSaysNone();
  ATabArrivingFromOutsideIsAttached();
  TheIncreasingRunIsTheLongest();
  AMoveIndexNamesTheTabItLandsBefore();
  if (failures) {
    std::cerr << failures << " of " << checks << " checks failed\n";
    return EXIT_FAILURE;
  }
  std::cout << "ok\n";
  return EXIT_SUCCESS;
}
