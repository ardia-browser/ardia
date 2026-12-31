#include <algorithm>
#include <cstdio>
#include <vector>

namespace base {
struct TimeDelta {};
template <typename T>
class WeakPtr {
 public:
  WeakPtr() = default;
  explicit WeakPtr(T* value) : value_(value) {}
  T* get() const { return value_; }
  T* operator->() const { return value_; }
  explicit operator bool() const { return value_; }

 private:
  T* value_ = nullptr;
};
}

namespace content {
struct WebContents {
  bool leave_handler = false;
  bool used = false;
  bool in_front_of_its_strip = false;
  bool typed_in = false;
  bool discarded = false;
  bool WasDiscarded() const { return discarded; }
  bool NeedToFireBeforeUnload() const { return leave_handler; }
};
}

namespace performance_manager {
namespace policies {
enum class CannotDiscardReason { kActiveTab, kOptedOut, kFormInteractions };
enum class CanDiscardResult { kEligible, kProtected };
struct DiscardEligibilityPolicy {
  enum class DiscardReason { PROACTIVE };
  template <typename Graph>
  static DiscardEligibilityPolicy* GetFromGraph(Graph* graph) { return &graph->eligibility; }
  template <typename Page>
  CanDiscardResult CanDiscardWithCustomRecentVisibilityWindow(
      const Page* page, DiscardReason, base::TimeDelta, std::vector<CannotDiscardReason>* kept_by) {
    const content::WebContents& tab = *page->contents;
    if (tab.leave_handler && tab.used) {
      kept_by->push_back(CannotDiscardReason::kOptedOut);
      return CanDiscardResult::kProtected;
    }
    if (tab.in_front_of_its_strip) kept_by->push_back(CannotDiscardReason::kActiveTab);
    if (tab.typed_in) kept_by->push_back(CannotDiscardReason::kFormInteractions);
    return kept_by->empty() ? CanDiscardResult::kEligible : CanDiscardResult::kProtected;
  }
};
}
struct Graph {
  policies::DiscardEligibilityPolicy eligibility;
};
struct PageNode {
  content::WebContents* contents = nullptr;
  Graph* graph = nullptr;
  Graph* GetGraph() const { return graph; }
};
struct PerformanceManager {
  static inline bool available = true;
  static inline Graph graph;
  static inline PageNode page;
  static bool IsAvailable() { return available; }
  static base::WeakPtr<PageNode> GetPrimaryPageNodeForWebContents(content::WebContents* contents) {
    page = {contents, &graph};
    return base::WeakPtr<PageNode>(&page);
  }
};
}

namespace mojom {
enum class LifecycleUnitDiscardReason { EXTERNAL };
}

namespace resource_coordinator {
struct TabLifecycleUnitExternal {
  content::WebContents* contents = nullptr;
  static TabLifecycleUnitExternal* FromWebContents(content::WebContents* contents) {
    static TabLifecycleUnitExternal unit;
    unit.contents = contents;
    return &unit;
  }
  bool DiscardTab(::mojom::LifecycleUnitDiscardReason) { return contents->discarded = true; }
};
}

namespace ardiacore {
struct TabBridge {
  static TabBridge* FromWebContents(content::WebContents*) { return nullptr; }
  bool closing_after_unload() const { return false; }
  bool holds_leave_ask() const { return false; }
};
}

#include "mac_idle_page.inc"
#include "linux_idle_page.inc"

namespace {

int failures = 0;

void Check(const char* host, const char* what, bool passed) {
  if (passed) return;
  std::printf("FAIL %s: %s\n", host, what);
  ++failures;
}

template <typename Sleeps>
void RunOn(const char* host, Sleeps sleeps) {
  using performance_manager::PerformanceManager;
  for (int bits = 0; bits < 16; ++bits) {
    content::WebContents tab;
    tab.leave_handler = bits & 1;
    tab.used = bits & 2;
    tab.in_front_of_its_strip = bits & 4;
    tab.typed_in = bits & 8;
    const bool may_sleep = !tab.typed_in && !(tab.leave_handler && tab.used);
    Check(host, "a page may sleep unless it was typed in or was used and asks before leaving",
          sleeps(&tab, false) == may_sleep);
    Check(host, "asking never puts a page to sleep", !tab.discarded);
    Check(host, "a page sleeps exactly when it may", sleeps(&tab, true) == may_sleep && tab.discarded == may_sleep);
  }
  content::WebContents unread;
  unread.leave_handler = true;
  PerformanceManager::available = false;
  Check(host, "a page Chromium can't judge stays awake", !sleeps(&unread, true) && !unread.discarded);
  PerformanceManager::available = true;
}

}

int main() {
  RunOn("Mac", SleepsOrCanSleep);
  RunOn("Linux", LinuxTabSleepsOrCanSleep);
  if (failures) return 1;
  std::puts("idle page sleep scenarios passed");
}
