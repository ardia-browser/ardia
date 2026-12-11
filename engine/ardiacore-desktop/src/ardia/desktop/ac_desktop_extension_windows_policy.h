#ifndef ARDIA_DESKTOP_AC_DESKTOP_EXTENSION_WINDOWS_POLICY_H_
#define ARDIA_DESKTOP_AC_DESKTOP_EXTENSION_WINDOWS_POLICY_H_

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <map>
#include <set>
#include <utility>
#include <vector>

namespace ardia::desktop_extension_windows {

inline constexpr int kNoTab = -1;
inline constexpr int kNoWindow = -1;

struct WindowKey {
  uint64_t app_window = 0;
  uint64_t profile = 0;

  friend bool operator==(const WindowKey&, const WindowKey&) = default;
  friend auto operator<=>(const WindowKey&, const WindowKey&) = default;
};

struct HostedTab {
  int tab = kNoTab;
  uint64_t parent = 0;
  uint64_t profile = 0;
};

class Membership {
 public:
  void SetList(uint64_t app_window, const std::vector<int>& tabs) {
    if (auto old = lists_.find(app_window); old != lists_.end()) {
      for (int tab : old->second) {
        auto named = listed_in_.find(tab);
        if (named != listed_in_.end() && named->second == app_window) {
          listed_in_.erase(named);
        }
      }
    }
    std::vector<int> unique;
    std::set<int> seen;
    for (int tab : tabs) {
      if (tab != kNoTab && seen.insert(tab).second) {
        unique.push_back(tab);
        listed_in_[tab] = app_window;
      }
    }
    lists_[app_window] = std::move(unique);
  }

  void Forget(uint64_t app_window) {
    SetList(app_window, {});
    lists_.erase(app_window);
  }

  void ForgetTab(int tab) { listed_in_.erase(tab); }

  bool Listed(uint64_t app_window) const { return lists_.contains(app_window); }

  std::map<WindowKey, std::vector<int>> Place(std::vector<HostedTab> tabs) const {
    std::sort(tabs.begin(), tabs.end(),
              [](const HostedTab& a, const HostedTab& b) { return a.tab < b.tab; });
    std::map<int, const HostedTab*> by_id;
    for (const HostedTab& tab : tabs) {
      by_id[tab.tab] = &tab;
    }
    std::map<WindowKey, std::vector<int>> placed;
    std::set<int> done;
    for (const auto& [app_window, list] : lists_) {
      for (int tab : list) {
        auto hosted = by_id.find(tab);
        auto named = listed_in_.find(tab);
        if (hosted == by_id.end() || named == listed_in_.end() ||
            named->second != app_window) {
          continue;
        }
        placed[{app_window, hosted->second->profile}].push_back(tab);
        done.insert(tab);
      }
    }
    for (const HostedTab& tab : tabs) {
      if (tab.parent == 0 || done.contains(tab.tab)) {
        continue;
      }
      placed[{tab.parent, tab.profile}].push_back(tab.tab);
    }
    return placed;
  }

 private:
  std::map<uint64_t, std::vector<int>> lists_;
  std::map<int, uint64_t> listed_in_;
};

inline int BeforeTab(const std::vector<int>& window_tabs,
                     const std::vector<int>& moving,
                     int index) {
  std::vector<int> remaining;
  for (int tab : window_tabs) {
    if (std::find(moving.begin(), moving.end(), tab) == moving.end()) {
      remaining.push_back(tab);
    }
  }
  return index >= 0 && index < static_cast<int>(remaining.size())
             ? remaining[index]
             : kNoTab;
}

inline int ChooseActive(const std::vector<int>& ordered,
                        const std::vector<int>& shown_oldest_first) {
  for (auto shown = shown_oldest_first.rbegin(); shown != shown_oldest_first.rend();
       ++shown) {
    if (std::find(ordered.begin(), ordered.end(), *shown) != ordered.end()) {
      return *shown;
    }
  }
  return ordered.empty() ? kNoTab : ordered.front();
}

struct WindowState {
  int id = kNoWindow;
  std::vector<int> tabs;
  int active = kNoTab;
};

struct Snapshot {
  std::vector<WindowState> windows;
  int focused = kNoWindow;

  const WindowState* Find(int id) const {
    for (const WindowState& window : windows) {
      if (window.id == id) {
        return &window;
      }
    }
    return nullptr;
  }

  std::pair<int, int> Locate(int tab) const {
    for (const WindowState& window : windows) {
      for (size_t index = 0; index < window.tabs.size(); ++index) {
        if (window.tabs[index] == tab) {
          return {window.id, static_cast<int>(index)};
        }
      }
    }
    return {kNoWindow, -1};
  }
};

enum class Change {
  kWindowCreated,
  kDetached,
  kAttached,
  kMoved,
  kActivated,
  kHighlighted,
  kWindowRemoved,
  kFocusChanged,
};

struct Event {
  Change change = Change::kFocusChanged;
  int window = kNoWindow;
  int tab = kNoTab;
  int index = -1;
  int to_index = -1;
  int previous_tab = kNoTab;

  friend bool operator==(const Event&, const Event&) = default;
};

inline std::vector<size_t> LongestIncreasingRun(const std::vector<int>& values) {
  std::vector<size_t> tails;
  std::vector<size_t> previous(values.size(), values.size());
  for (size_t i = 0; i < values.size(); ++i) {
    auto slot = std::lower_bound(
        tails.begin(), tails.end(), values[i],
        [&values](size_t tail, int value) { return values[tail] < value; });
    if (slot != tails.begin()) {
      previous[i] = *(slot - 1);
    }
    if (slot == tails.end()) {
      tails.push_back(i);
    } else {
      *slot = i;
    }
  }
  std::vector<size_t> run;
  for (size_t at = tails.empty() ? values.size() : tails.back(); at < values.size();
       at = previous[at]) {
    run.push_back(at);
  }
  std::reverse(run.begin(), run.end());
  return run;
}

inline std::vector<Event> Diff(const Snapshot& before,
                               const Snapshot& after,
                               const std::set<int>& arrived = {}) {
  std::vector<Event> events;
  for (const WindowState& window : after.windows) {
    if (!before.Find(window.id)) {
      events.push_back({.change = Change::kWindowCreated, .window = window.id});
    }
  }
  for (const WindowState& window : after.windows) {
    for (size_t index = 0; index < window.tabs.size(); ++index) {
      const int tab = window.tabs[index];
      const auto [old_window, old_index] = before.Locate(tab);
      if (old_window != kNoWindow && old_window != window.id) {
        events.push_back({.change = Change::kDetached,
                          .window = old_window,
                          .tab = tab,
                          .index = old_index});
      }
      if ((old_window != kNoWindow && old_window != window.id) ||
          (old_window == kNoWindow && arrived.contains(tab))) {
        events.push_back({.change = Change::kAttached,
                          .window = window.id,
                          .tab = tab,
                          .index = static_cast<int>(index)});
      }
    }
  }
  for (const WindowState& window : after.windows) {
    const WindowState* old = before.Find(window.id);
    if (!old) {
      continue;
    }
    std::vector<int> stayed;
    std::vector<int> old_positions;
    std::vector<int> new_positions;
    for (size_t index = 0; index < window.tabs.size(); ++index) {
      auto found = std::find(old->tabs.begin(), old->tabs.end(), window.tabs[index]);
      if (found != old->tabs.end()) {
        stayed.push_back(window.tabs[index]);
        old_positions.push_back(static_cast<int>(found - old->tabs.begin()));
        new_positions.push_back(static_cast<int>(index));
      }
    }
    const std::vector<size_t> kept = LongestIncreasingRun(old_positions);
    std::set<size_t> in_place(kept.begin(), kept.end());
    for (size_t i = 0; i < stayed.size(); ++i) {
      if (!in_place.contains(i)) {
        events.push_back({.change = Change::kMoved,
                          .window = window.id,
                          .tab = stayed[i],
                          .index = old_positions[i],
                          .to_index = new_positions[i]});
      }
    }
  }
  for (const WindowState& window : after.windows) {
    const WindowState* old = before.Find(window.id);
    const int was_active = old ? old->active : kNoTab;
    if (window.active == kNoTab || window.active == was_active) {
      continue;
    }
    const bool previous_open =
        was_active != kNoTab && after.Locate(was_active).first != kNoWindow;
    events.push_back({.change = Change::kActivated,
                      .window = window.id,
                      .tab = window.active,
                      .previous_tab = previous_open ? was_active : kNoTab});
    events.push_back({.change = Change::kHighlighted,
                      .window = window.id,
                      .tab = window.active});
  }
  for (const WindowState& window : before.windows) {
    if (!after.Find(window.id)) {
      events.push_back({.change = Change::kWindowRemoved, .window = window.id});
    }
  }
  if (before.focused != after.focused) {
    events.push_back({.change = Change::kFocusChanged, .window = after.focused});
  }
  return events;
}

}

#endif
