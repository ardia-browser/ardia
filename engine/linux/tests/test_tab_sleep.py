import pathlib
import tempfile
import unittest

from support import VALUES, compile_and_run, ROOT, LINUX


STUBS = {
    'base/time/time.h': r'''
#pragma once
namespace base {
struct TimeDelta { double seconds = 0; };
inline TimeDelta Seconds(double seconds) { return TimeDelta{seconds}; }
}
''',
    'base/memory/weak_ptr.h': r'''
#pragma once
namespace base {
template <typename T>
class WeakPtr {
 public:
  WeakPtr() = default;
  explicit WeakPtr(T* value) : value_(value) {}
  T* get() const { return value_; }
  T* operator->() const { return value_; }
  explicit operator bool() const { return value_ != nullptr; }
 private:
  T* value_ = nullptr;
};
}
''',
    'content/public/browser/web_contents.h': r'''
#pragma once
namespace content { class WebContents { public: int id = 0; bool discarded = false; bool WasDiscarded() const { return discarded; } }; }
''',
    'components/performance_manager/public/graph/graph.h': r'''
#pragma once
namespace performance_manager {
namespace policies { class DiscardEligibilityPolicy; class PageDiscardingHelper; }
class Graph {
 public:
  policies::DiscardEligibilityPolicy* eligibility = nullptr;
  policies::PageDiscardingHelper* discarding = nullptr;
};
}
''',
    'components/performance_manager/public/graph/page_node.h': r'''
#pragma once
#include "components/performance_manager/public/graph/graph.h"
namespace performance_manager {
class PageNode {
 public:
  Graph* graph = nullptr;
  bool uses_web_rtc = false;
  Graph* GetGraph() const { return graph; }
  bool UsesWebRTC() const { return uses_web_rtc; }
};
}
''',
    'components/performance_manager/public/performance_manager.h': r'''
#pragma once
#include "base/memory/weak_ptr.h"
#include "components/performance_manager/public/graph/page_node.h"
#include "content/public/browser/web_contents.h"
namespace performance_manager {
class PerformanceManager {
 public:
  static inline bool available = true;
  static inline content::WebContents* contents = nullptr;
  static inline PageNode* page = nullptr;
  static bool IsAvailable() { return available; }
  static base::WeakPtr<PageNode> GetPrimaryPageNodeForWebContents(content::WebContents* value) {
    return base::WeakPtr<PageNode>(value == contents ? page : nullptr);
  }
};
}
''',
    'chrome/browser/performance_manager/policies/cannot_discard_reason.h': r'''
#pragma once
namespace performance_manager::policies {
enum class CannotDiscardReason { kNotATab = 0, kAlreadyDiscarded = 1, kDiscardAttempted = 2, kVisible = 3, kActiveTab = 9, kOptedOut = 12, kNotificationsEnabled = 13, kPinnedTab = 23, kBackgroundActivity = 25, kFormInteractions = 26, kUserEdits = 27 };
}
''',
    'chrome/browser/performance_manager/policies/discard_eligibility_policy.h': r'''
#pragma once
#include <vector>
#include "base/time/time.h"
#include "chrome/browser/performance_manager/policies/cannot_discard_reason.h"
#include "components/performance_manager/public/graph/graph.h"
#include "components/performance_manager/public/graph/page_node.h"
namespace performance_manager::policies {
enum class CanDiscardResult { kEligible = 0, kProtected = 1, kDisallowed = 2 };
class DiscardEligibilityPolicy {
 public:
  enum class DiscardReason { EXTERNAL, URGENT, PROACTIVE, SUGGESTED, FROZEN_WITH_GROWING_MEMORY };
  static DiscardEligibilityPolicy* GetFromGraph(Graph* graph) { return graph ? graph->eligibility : nullptr; }
  CanDiscardResult result = CanDiscardResult::kEligible;
  std::vector<CannotDiscardReason> reasons;
  mutable const PageNode* asked_page = nullptr;
  mutable DiscardReason asked_reason = DiscardReason::EXTERNAL;
  mutable double asked_seconds = -1;
  CanDiscardResult CanDiscardWithCustomRecentVisibilityWindow(
      const PageNode* page_node, DiscardReason discard_reason, base::TimeDelta minimum_time_in_background,
      std::vector<CannotDiscardReason>* cannot_discard_reasons = nullptr) const {
    asked_page = page_node;
    asked_reason = discard_reason;
    asked_seconds = minimum_time_in_background.seconds;
    if (cannot_discard_reasons) *cannot_discard_reasons = reasons;
    return result;
  }
};
}
''',
    'chrome/browser/performance_manager/policies/page_discarding_helper.h': r'''
#pragma once
#include <vector>
#include "chrome/browser/performance_manager/policies/discard_eligibility_policy.h"
namespace performance_manager::policies {
class PageDiscardingHelper {
 public:
  static PageDiscardingHelper* GetFromGraph(Graph* graph) { return graph ? graph->discarding : nullptr; }
  bool succeed = true;
  std::vector<std::vector<const PageNode*>> discarded;
  std::vector<DiscardEligibilityPolicy::DiscardReason> reasons;
  bool ImmediatelyDiscardMultiplePages(const std::vector<const PageNode*>& page_nodes,
                                       DiscardEligibilityPolicy::DiscardReason discard_reason,
                                       bool ignore_recent_visibility = true) {
    (void)ignore_recent_visibility;
    discarded.push_back(page_nodes);
    reasons.push_back(discard_reason);
    return succeed;
  }
};
}
''',
}


class TabSleepTests(unittest.TestCase):
    def test_infinite_tab_freezing_after_recent_audibility_expires(self):
        patch = (ROOT.parent / 'patches/chromium-freeze-spares-live-connections.patch').read_text()
        policy = patch.split('--- a/content/browser/BUILD.gn')[0]
        added = '\n'.join(line[1:] for line in policy.splitlines() if line.startswith('+'))
        helpers = added[added.index('bool ArdiaPage'):added.index('  bool has_live_connection')]
        decision = '\n'.join(line[1:] for line in policy.splitlines() if line.startswith((' ', '+')))
        condition = decision.split('FreezingType::kInfiniteTabs) &&', 1)[1].split(') {', 1)[0]
        with tempfile.TemporaryDirectory(prefix='ardia-freeze-') as directory:
            include = pathlib.Path(directory)
            weak = 'base/memory/weak_ptr.h'
            (include / weak).parent.mkdir(parents=True)
            (include / weak).write_text(STUBS[weak])
            (include / 'page.inc').write_text(helpers)
            (include / 'decision.inc').write_text(f'return {condition};\n')
            compile_and_run(self, 'infinite-freeze', [ROOT / 'tests/fixtures/infinite_tab_freezing.cc'],
                            extra_includes=[include])

    def test_a_hidden_tab_sleeps_only_when_chrome_allows_it(self):
        with tempfile.TemporaryDirectory(prefix='ardia-tab-sleep-') as directory:
            include = pathlib.Path(directory) / 'include'
            for path, text in {'base/values.h': VALUES, **STUBS}.items():
                (include / path).parent.mkdir(parents=True, exist_ok=True)
                (include / path).write_text(text)
            output = compile_and_run(self, 'tab-sleep', [
                LINUX / 'ac_linux_tab_sleep.cc',
                ROOT.parent / 'desktop/src/ardia/desktop/ac_desktop_sleep_core.cc',
                ROOT / 'tests/fixtures/tab_sleep_scenarios.cc',
            ], extra_includes=[include, ROOT.parent / 'desktop/src'])
        self.assertIn('tab sleep scenarios passed', output)

    def test_mac_and_shared_sleep_use_the_current_webrtc_signal(self):
        mac = (ROOT.parent / 'core/src/ardia/core/ac_discard_veto.mm').read_text()
        vetoes = mac[mac.index('std::vector<DiscardVeto> DiscardVetoesFor('):]
        vetoes = vetoes[:vetoes.index('\n}\n')]
        self.assertIn('content::ArdiaFrameHasLiveConnection(frame)', vetoes)
        self.assertIn('DiscardVeto::kLiveWebRTC', vetoes)
        self.assertIn('page->UsesWebRTC()', mac)
        mac_codes = (ROOT.parent / 'core/src/ardia/core/ac_discard_veto.h').read_text()
        self.assertIn('kLiveWebRTC = 104,', mac_codes)
        core = (ROOT.parent / 'desktop/src/ardia/desktop/ac_desktop_sleep_core.cc').read_text()
        self.assertIn('page->UsesWebRTC()', core)
        self.assertIn('WithLiveWebRTC(kept_awake, target->page.get())', core)
        windows = (ROOT.parent.parent / 'engine/windows/src/ardia/win/kept_pages.h').read_text()
        self.assertIn('kLiveConnection = ardia::desktop::kDesktopKeptByLiveWebRTC;', windows)
        for source in (mac, core):
            self.assertNotIn('Sticky', source)
        self.assertNotIn('ArdiaFrameHasLiveConnection', core)

    def test_mac_discard_vetoes_and_memory_saver(self):
        mac_source = ROOT.parent / 'core/src'
        veto = mac_source / 'ardia/core/ac_discard_veto'
        chromium_headers = {line.split('"')[1] for suffix in ('.h', '.mm') for line in veto.with_suffix(suffix).read_text().splitlines()
                            if line.startswith('#include "') and not (mac_source / line.split('"')[1]).exists()}
        with tempfile.TemporaryDirectory(prefix='ardia-mac-discard-veto-') as directory:
            include = pathlib.Path(directory) / 'include'
            chromium_headers.update(('content/browser/renderer_host/render_frame_host_impl.h',
                                     'third_party/blink/public/common/scheduler/web_scheduler_tracked_feature.h'))
            for name in chromium_headers:
                (include / name).parent.mkdir(parents=True, exist_ok=True)
                (include / name).write_text('#pragma once\n')
            patch = (ROOT.parent / 'patches/chromium-freeze-spares-live-connections.patch').read_text()
            (include / 'content/common').mkdir(parents=True, exist_ok=True)
            (include / 'content/common/content_export.h').write_text('#define CONTENT_EXPORT\n')
            for name in ('content/public/browser/ardia_live_connection.h',
                         'content/browser/renderer_host/ardia_live_connection.cc'):
                lines = patch.split('+++ b/' + name + '\n')[1].split('--- /dev/null')[0].splitlines()
                (include / name).write_text(''.join(line[1:] + '\n' for line in lines if line.startswith('+')))
            output = compile_and_run(self, 'mac-discard-veto', [
                ROOT / 'tests/fixtures/mac_discard_veto_scenarios.cc',
            ], extra_includes=[include, mac_source])
        self.assertIn('mac discard veto scenarios passed', output)

    def test_the_markers_a_closed_connection_leaves_are_not_live(self):
        patch = (ROOT.parent / 'patches/chromium-freeze-spares-live-connections.patch').read_text()
        files = {
            'content/common/content_export.h': '#define CONTENT_EXPORT\n',
            'third_party/blink/public/common/scheduler/web_scheduler_tracked_feature.h': r'''
#pragma once
namespace blink::scheduler {
enum class WebSchedulerTrackedFeature {
  kWebSocket, kWebSocketSticky, kWebTransport, kWebTransportSticky,
  kWebRTC, kWebRTCSticky, kOutstandingNetworkRequestDirectSocket,
};
}
''',
            'content/browser/renderer_host/render_frame_host_impl.h': r'''
#pragma once
#include <set>
#include "third_party/blink/public/common/scheduler/web_scheduler_tracked_feature.h"
namespace content {
class RenderFrameHost {};
class RenderFrameHostImpl : public RenderFrameHost {
 public:
  struct Features {
    std::set<blink::scheduler::WebSchedulerTrackedFeature> values;
    bool Has(blink::scheduler::WebSchedulerTrackedFeature feature) const { return values.contains(feature); }
  };
  Features features;
  Features GetBackForwardCacheDisablingFeatures() const { return features; }
};
}
''',
            'scenarios.cc': r'''
#include <cstdio>
#include "content/browser/renderer_host/ardia_live_connection.cc"
int main() {
  using Feature = blink::scheduler::WebSchedulerTrackedFeature;
  content::RenderFrameHostImpl frame;
  int failures = 0;
  for (Feature left : {Feature::kWebSocketSticky, Feature::kWebTransportSticky, Feature::kWebRTCSticky}) {
    frame.features.values = {left};
    if (content::ArdiaFrameHasLiveConnection(&frame)) {
      std::printf("a closed connection still counts as live: marker %d\n", static_cast<int>(left));
      ++failures;
    }
  }
  frame.features.values = {Feature::kOutstandingNetworkRequestDirectSocket};
  if (!content::ArdiaFrameHasLiveConnection(&frame)) {
    std::puts("an open connection does not count as live");
    ++failures;
  }
  return failures;
}
''',
        }
        for name in ('content/public/browser/ardia_live_connection.h',
                     'content/browser/renderer_host/ardia_live_connection.cc'):
            added = patch.split('+++ b/' + name + '\n')[1].split('--- /dev/null')[0].split('diff --git ')[0]
            files[name] = ''.join(line[1:] + '\n' for line in added.splitlines() if line.startswith('+'))
        with tempfile.TemporaryDirectory(prefix='ardia-live-connection-') as directory:
            include = pathlib.Path(directory)
            for name, text in files.items():
                (include / name).parent.mkdir(parents=True, exist_ok=True)
                (include / name).write_text(text)
            compile_and_run(self, 'live-connection', [include / 'scenarios.cc'], extra_includes=[include])

    def test_an_open_connection_is_reported_in_every_reachable_state(self):
        patch = (ROOT.parent / 'patches/chromium-freeze-spares-live-connections.patch').read_text()
        tracker = patch.split('+++ b/third_party/blink/renderer/platform/scheduler/common/'
                              'back_forward_cache_disabling_feature_tracker.cc\n')[1].split('diff --git ')[0]
        patched = ''.join(line[1:] + '\n' for line in tracker.splitlines() if line.startswith((' ', '+')))
        report = patched[patched.index('void BackForwardCacheDisablingFeatureTracker::ReportFeaturesToDelegate()'):]
        report = report[:report.index(';', report.index('BlockingDetails details(')) + 1]
        source = r'''
#include <algorithm>
#include <array>
#include <cstdio>
#include <map>
#include <set>
#include <vector>

struct SchedulingPolicy { enum class Feature { kOutstandingNetworkRequestDirectSocket, kOther }; };
using Feature = SchedulingPolicy::Feature;

struct FeatureAndJSLocationBlockingBFCache {
  SchedulingPolicy::Feature feature;
  int line;
  FeatureAndJSLocationBlockingBFCache(SchedulingPolicy::Feature f, int l) : feature(f), line(l) {}
  FeatureAndJSLocationBlockingBFCache(SchedulingPolicy::Feature f, std::nullptr_t) : feature(f), line(0) {}
  SchedulingPolicy::Feature Feature() const { return feature; }
  bool operator==(const FeatureAndJSLocationBlockingBFCache&) const = default;
};

struct BFCacheBlockingFeatureAndLocations {
  std::vector<FeatureAndJSLocationBlockingBFCache> details_list;
  void MaybeAdd(const FeatureAndJSLocationBlockingBFCache& details) {
    if (std::ranges::find(details_list, details) == details_list.end() && details_list.size() < 2) {
      details_list.push_back(details);
    }
  }
  void Erase(const FeatureAndJSLocationBlockingBFCache& details) {
    auto it = std::ranges::find(details_list, details);
    if (it != details_list.end()) details_list.erase(it);
  }
  bool operator==(const BFCacheBlockingFeatureAndLocations&) const = default;
};

struct FrameOrWorkerScheduler {
  struct Delegate {
    struct BlockingDetails {
      const BFCacheBlockingFeatureAndLocations& non_sticky;
      const BFCacheBlockingFeatureAndLocations& sticky;
    };
  };
};

struct BackForwardCacheDisablingFeatureTracker {
  bool feature_report_scheduled_ = false;
  std::map<Feature, int> back_forward_cache_disabling_feature_counts_;
  BFCacheBlockingFeatureAndLocations non_sticky_features_and_js_locations_;
  BFCacheBlockingFeatureAndLocations sticky_features_and_js_locations_;
  BFCacheBlockingFeatureAndLocations last_reported_non_sticky_;
  BFCacheBlockingFeatureAndLocations last_reported_sticky_;
  BFCacheBlockingFeatureAndLocations browser;
  void ReportFeaturesToDelegate();
};

''' + report + r'''
  browser = details.non_sticky;
}

struct State {
  BackForwardCacheDisablingFeatureTracker tracker;
  std::array<int, 4> holders{};
};

Feature FeatureOf(int holder) {
  return holder < 2 ? Feature::kOutstandingNetworkRequestDirectSocket : Feature::kOther;
}

std::vector<int> Key(const State& state) {
  std::vector<int> key(state.holders.begin(), state.holders.end());
  for (const auto* list : {&state.tracker.non_sticky_features_and_js_locations_, &state.tracker.browser,
                           &state.tracker.last_reported_non_sticky_}) {
    key.push_back(-1);
    for (const auto& entry : list->details_list) key.push_back(entry.line * 2 + static_cast<int>(entry.feature));
  }
  return key;
}

int main() {
  std::set<std::vector<int>> seen;
  std::vector<State> pending{State{}};
  seen.insert(Key(pending.back()));
  while (!pending.empty()) {
    const State from = pending.back();
    pending.pop_back();
    for (int action = 0; action < 9; ++action) {
      State state = from;
      auto& tracker = state.tracker;
      if (action == 8) {
        tracker.ReportFeaturesToDelegate();
        const bool open = state.holders[0] + state.holders[1] > 0;
        const bool told = std::ranges::any_of(tracker.browser.details_list, [](const auto& entry) {
          return entry.feature == Feature::kOutstandingNetworkRequestDirectSocket;
        });
        if (open != told) {
          std::printf("holders %d %d %d %d: browser told open=%d\n", state.holders[0], state.holders[1],
                      state.holders[2], state.holders[3], told);
          return 1;
        }
      } else {
        const int holder = action % 4;
        const bool opens = action < 4;
        if (opens ? state.holders[holder] == 2 : state.holders[holder] == 0) continue;
        const FeatureAndJSLocationBlockingBFCache entry(FeatureOf(holder), holder + 1);
        auto& counts = tracker.back_forward_cache_disabling_feature_counts_;
        if (opens) {
          ++state.holders[holder];
          ++counts[entry.feature];
          tracker.non_sticky_features_and_js_locations_.MaybeAdd(entry);
        } else {
          --state.holders[holder];
          if (--counts[entry.feature] == 0) counts.erase(entry.feature);
          tracker.non_sticky_features_and_js_locations_.Erase(entry);
        }
      }
      if (seen.insert(Key(state)).second) pending.push_back(state);
    }
  }
  return 0;
}
'''
        with tempfile.TemporaryDirectory(prefix='ardia-connection-reports-') as directory:
            scenarios = pathlib.Path(directory) / 'scenarios.cc'
            scenarios.write_text(source)
            compile_and_run(self, 'connection-reports', [scenarios])

    def test_the_mac_checks_and_sleeps_an_unused_tab_in_one_call(self):
        mac = (ROOT.parent / 'core/src/ardia/core/ardiacore_tab.mm').read_text()
        body = mac[mac.index('- (NSArray<NSNumber*>*)sleepIfUnusedFor:(NSTimeInterval)seconds {'):]
        body = body[:body.index('\n}\n')]
        self.assertLess(body.index('[self sleepIfHiddenFor:seconds]'), body.index('OnlySoftDiscardKeeps(kept)'))
        self.assertLess(body.index('OnlySoftDiscardKeeps(kept)'), body.index('[self discard]'))
        self.assertNotIn('dispatch', body)
        self.assertNotIn('PostTask', body)


if __name__ == '__main__':
    unittest.main()
