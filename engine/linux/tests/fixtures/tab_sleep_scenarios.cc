#include <cassert>
#include <cstdio>
#include <limits>
#include <vector>

#include "ardia/linux/ac_linux_tab_sleep.h"
#include "chrome/browser/performance_manager/policies/discard_eligibility_policy.h"
#include "chrome/browser/performance_manager/policies/page_discarding_helper.h"
#include "components/performance_manager/public/performance_manager.h"

using namespace ardiacore;
namespace policies = performance_manager::policies;
using performance_manager::PerformanceManager;

namespace {

base::ListValue Args(base::Value value) {
  base::ListValue list;
  list.Append(std::move(value));
  return list;
}

std::vector<int> Codes(const base::ListValue& list) {
  std::vector<int> codes;
  for (size_t index = 0; index < list.size(); ++index) {
    assert(list[index].is_int());
    codes.push_back(list[index].GetInt());
  }
  return codes;
}

struct World {
  content::WebContents contents;
  performance_manager::Graph graph;
  performance_manager::PageNode page;
  policies::DiscardEligibilityPolicy eligibility;
  policies::PageDiscardingHelper discarding;
  World() {
    graph.eligibility = &eligibility;
    graph.discarding = &discarding;
    page.graph = &graph;
    PerformanceManager::available = true;
    PerformanceManager::contents = &contents;
    PerformanceManager::page = &page;
  }
};

const std::vector<int> kUnavailable{kLinuxSleepUnavailable};

enum class DispatchEventResult {
  kNotCanceled,
  kCanceledByEventHandler,
  kCanceledByDefaultEventHandler,
  kCanceledBeforeDispatch,
};

struct Document {
  bool edited = false;
  void DidHaveUserEdit() { edited = true; }
};

struct KeyboardEvent {
  int flags;
  bool isTrusted() const { return flags & 1; }
  bool ctrlKey() const { return flags & 2; }
  bool altKey() const { return flags & 4; }
  bool metaKey() const { return flags & 8; }
  bool shiftKey() const { return flags & 16; }
};

struct HTMLCanvasElement {};
struct Node {
  bool canvas;
  DispatchEventResult result;
  Document document;
  Document adopted;
  bool moved = false;
  Document& GetDocument() { return moved ? adopted : document; }
  DispatchEventResult DispatchEvent(KeyboardEvent&) {
    moved = true;
    return result;
  }
};

template <typename T>
bool IsA(Node* node) { return node->canvas; }

namespace ui {
struct DomKey {
  int code;
  bool IsCharacter() const { return code >= 0; }
  unsigned ToCharacter() const { assert(IsCharacter()); return code; }
};
}

struct WebKeyboardEvent {
  int dom_key;
};

void KeyDown(Node* node, KeyboardEvent* event, [[maybe_unused]] WebKeyboardEvent web_event) {
  DispatchEventResult dispatch_result;
  do {
#include "canvas_keydown.inc"
  } while (false);
}

void CanvasDraftKeepsTheTab() {
  using Result = DispatchEventResult;
  for (bool canvas : {true, false}) {
    for (auto result : {Result::kCanceledByEventHandler, Result::kNotCanceled,
                        Result::kCanceledByDefaultEventHandler, Result::kCanceledBeforeDispatch}) {
      for (int flags = 0; flags < 32; ++flags) {
        for (int key : {65, 32, 0x4e00, 0x1f642, -1, 8, 9, 13, 27, 127}) {
          Node node{canvas, result, {}, {}};
          KeyboardEvent event{flags};
          KeyDown(&node, &event, {key});
          const bool draft = canvas && result == Result::kCanceledByEventHandler &&
                             (flags == 1 || flags == 17) && key >= 32 && key != 127;
          assert(node.document.edited == draft);
          assert(!node.adopted.edited);
          World w;
          if (node.document.edited) {
            w.eligibility.result = policies::CanDiscardResult::kProtected;
            w.eligibility.reasons = {policies::CannotDiscardReason::kUserEdits};
          }
          const auto expected = draft ? std::vector<int>{27} : std::vector<int>{};
          assert(Codes(SleepLinuxTabIfUnused(&w.contents, 0, {})) == expected);
          assert(w.discarding.discarded.empty() == draft);
        }
      }
    }
  }
}

void ParsesHiddenTime() {
  assert(ParseLinuxSleepSeconds(Args(base::Value(3600))) == 3600.0);
  assert(ParseLinuxSleepSeconds(Args(base::Value(1.5))) == 1.5);
  assert(ParseLinuxSleepSeconds(Args(base::Value(0))) == 0.0);
  assert(!ParseLinuxSleepSeconds(base::ListValue()));
  assert(!ParseLinuxSleepSeconds(Args(base::Value(-1))));
  assert(!ParseLinuxSleepSeconds(Args(base::Value(std::numeric_limits<double>::infinity()))));
  assert(!ParseLinuxSleepSeconds(Args(base::Value(std::numeric_limits<double>::quiet_NaN()))));
  assert(!ParseLinuxSleepSeconds(Args(base::Value(1e9))));
  assert(!ParseLinuxSleepSeconds(Args(base::Value("3600"))));
  assert(!ParseLinuxSleepSeconds(Args(base::Value(true))));
  base::ListValue two;
  two.Append(base::Value(1));
  two.Append(base::Value(2));
  assert(!ParseLinuxSleepSeconds(two));
}

void SleepsAnEligibleTab() {
  World w;
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 3600)).empty());
  assert(w.eligibility.asked_page == &w.page);
  assert(w.eligibility.asked_reason == policies::DiscardEligibilityPolicy::DiscardReason::PROACTIVE);
  assert(w.eligibility.asked_seconds == 3600);
  assert(w.discarding.discarded.size() == 1 && w.discarding.discarded[0] == std::vector<const performance_manager::PageNode*>{&w.page});
  assert(w.discarding.reasons[0] == policies::DiscardEligibilityPolicy::DiscardReason::PROACTIVE);
}

void AnAsleepTabIsNeverAFreshSleep() {
  World w;
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 3600)).empty());
  w.contents.discarded = true;
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 3600)) == kUnavailable);
  assert(Codes(SleepLinuxTabIfUnused(&w.contents, 3600, {})) == kUnavailable);
  w.eligibility.result = policies::CanDiscardResult::kProtected;
  w.eligibility.reasons = {policies::CannotDiscardReason::kNotificationsEnabled};
  assert(Codes(SleepLinuxTabIfUnused(&w.contents, 3600, {})) == kUnavailable);
  assert(w.discarding.discarded.size() == 1);
  PerformanceManager::available = false;
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 3600)) == kUnavailable);
}

void ReportsWhatKeptIt() {
  World w;
  w.eligibility.result = policies::CanDiscardResult::kProtected;
  w.eligibility.reasons = {policies::CannotDiscardReason::kVisible, policies::CannotDiscardReason::kFormInteractions};
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 600)) == (std::vector<int>{3, 26}));
  assert(w.discarding.discarded.empty());
  w.eligibility.result = policies::CanDiscardResult::kDisallowed;
  w.eligibility.reasons = {};
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 600)) == kUnavailable);
  assert(w.discarding.discarded.empty());
}

void UnavailableWithoutChrome() {
  {
    World w;
    assert(Codes(SleepLinuxTabIfHidden(nullptr, 60)) == kUnavailable);
    PerformanceManager::available = false;
    assert(Codes(SleepLinuxTabIfHidden(&w.contents, 60)) == kUnavailable);
  }
  {
    World w;
    content::WebContents other;
    assert(Codes(SleepLinuxTabIfHidden(&other, 60)) == kUnavailable);
  }
  {
    World w;
    w.graph.eligibility = nullptr;
    assert(Codes(SleepLinuxTabIfHidden(&w.contents, 60)) == kUnavailable);
  }
  {
    World w;
    w.graph.discarding = nullptr;
    assert(Codes(SleepLinuxTabIfHidden(&w.contents, 60)) == kUnavailable && w.eligibility.asked_page == nullptr);
  }
  {
    World w;
    w.discarding.succeed = false;
    assert(Codes(SleepLinuxTabIfHidden(&w.contents, 60)) == kUnavailable && w.discarding.discarded.size() == 1);
  }
}

void HardKeepsRefuseEvenWhenChromeWouldSleep() {
  World w;
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 60, {.posted_document = true, .before_unload = true, .download = true})) == (std::vector<int>{100, 101, 102}));
  assert(Codes(SleepLinuxTabIfUnused(&w.contents, 60, {.download = true})) == (std::vector<int>{102}));
  assert(w.discarding.discarded.empty());
}

void ALiveWebRTCPeerKeepsTheTabUntilItCloses() {
  using R = policies::CannotDiscardReason;
  World w;
  w.page.uses_web_rtc = true;
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 60)) == (std::vector<int>{ardia::desktop::kDesktopKeptByLiveWebRTC}));
  assert(Codes(SleepLinuxTabIfUnused(&w.contents, 60, {})) == (std::vector<int>{104}));
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 60, {.download = true})) == (std::vector<int>{102, 104}));
  w.eligibility.result = policies::CanDiscardResult::kProtected;
  w.eligibility.reasons = {R::kNotificationsEnabled, R::kBackgroundActivity};
  assert(Codes(SleepLinuxTabIfUnused(&w.contents, 60, {})) == (std::vector<int>{104, 13, 25}));
  assert(w.discarding.discarded.empty());
  w.page.uses_web_rtc = false;
  w.eligibility.result = policies::CanDiscardResult::kEligible;
  w.eligibility.reasons = {};
  assert(Codes(SleepLinuxTabIfHidden(&w.contents, 60)).empty());
  assert(w.discarding.discarded.size() == 1);
}

void UnusedPassesOnlySoftKeeps() {
  using R = policies::CannotDiscardReason;
  {
    World w;
    w.eligibility.result = policies::CanDiscardResult::kProtected;
    w.eligibility.reasons = {R::kNotificationsEnabled, R::kBackgroundActivity, R::kPinnedTab};
    assert(Codes(SleepLinuxTabIfHidden(&w.contents, 60)) == (std::vector<int>{13, 25, 23}));
    assert(w.discarding.discarded.empty());
    assert(Codes(SleepLinuxTabIfUnused(&w.contents, 60, {})) == (std::vector<int>{kLinuxSleptPastSoftKeeps}));
    assert(w.discarding.discarded.size() == 1 && w.discarding.reasons[0] == policies::DiscardEligibilityPolicy::DiscardReason::EXTERNAL);
  }
  {
    World w;
    w.eligibility.result = policies::CanDiscardResult::kProtected;
    w.eligibility.reasons = {R::kNotificationsEnabled, R::kFormInteractions};
    assert(Codes(SleepLinuxTabIfUnused(&w.contents, 60, {})) == (std::vector<int>{13, 26}));
    w.eligibility.reasons = {R::kBackgroundActivity};
    assert(Codes(SleepLinuxTabIfUnused(&w.contents, 60, {.before_unload = true})) == (std::vector<int>{101, 25}));
    w.eligibility.reasons = {R::kVisible};
    assert(Codes(SleepLinuxTabIfUnused(&w.contents, 60, {})) == (std::vector<int>{3}));
    assert(w.discarding.discarded.empty());
  }
  {
    World w;
    w.eligibility.result = policies::CanDiscardResult::kProtected;
    w.eligibility.reasons = {R::kNotificationsEnabled};
    w.discarding.succeed = false;
    assert(Codes(SleepLinuxTabIfUnused(&w.contents, 60, {})) == (std::vector<int>{13}));
  }
  {
    World w;
    assert(Codes(SleepLinuxTabIfUnused(&w.contents, 60, {})).empty());
    assert(w.discarding.reasons[0] == policies::DiscardEligibilityPolicy::DiscardReason::PROACTIVE);
  }
}

}

int main() {
  CanvasDraftKeepsTheTab();
  ParsesHiddenTime();
  SleepsAnEligibleTab();
  AnAsleepTabIsNeverAFreshSleep();
  ReportsWhatKeptIt();
  UnavailableWithoutChrome();
  HardKeepsRefuseEvenWhenChromeWouldSleep();
  ALiveWebRTCPeerKeepsTheTabUntilItCloses();
  UnusedPassesOnlySoftKeeps();
  std::puts("tab sleep scenarios passed");
}
