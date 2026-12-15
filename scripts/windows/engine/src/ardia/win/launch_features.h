#ifndef ARDIA_WIN_LAUNCH_FEATURES_H_
#define ARDIA_WIN_LAUNCH_FEATURES_H_

#include <algorithm>
#include <string>
#include <string_view>
#include <vector>

namespace ardia_win::launch_features {

inline constexpr std::string_view kEnableFeatures = "enable-features";
inline constexpr std::string_view kDisableFeatures = "disable-features";
inline constexpr std::string_view kV8HighPriorityThreads =
    "V8ConcurrentSparkplug,V8ConcurrentSparkplugHighPriorityThreads,"
    "V8ConcurrentMaglevHighPriorityThreads,"
    "V8ConcurrentMarkingHighPriorityThreads";
inline constexpr std::string_view kFrozenTabMemoryPoll =
    "MemoryMeasurementInFreezingPolicy";

inline std::string_view Trimmed(std::string_view entry) {
  constexpr std::string_view kSpace = " \t\r\n";
  const size_t first = entry.find_first_not_of(kSpace);
  if (first == std::string_view::npos) {
    return std::string_view();
  }
  const size_t last = entry.find_last_not_of(kSpace);
  return entry.substr(first, last - first + 1);
}

inline std::vector<std::string_view> Entries(std::string_view list) {
  std::vector<std::string_view> entries;
  while (!list.empty()) {
    const size_t comma = list.find(',');
    const std::string_view entry = Trimmed(list.substr(0, comma));
    if (!entry.empty()) {
      entries.push_back(entry);
    }
    if (comma == std::string_view::npos) {
      break;
    }
    list.remove_prefix(comma + 1);
  }
  return entries;
}

inline std::string_view FeatureName(std::string_view switch_name,
                                    std::string_view entry) {
  const std::string_view delimiters =
      switch_name == kEnableFeatures
          ? std::string_view(":<")
          : (switch_name == kDisableFeatures ? std::string_view("<")
                                             : std::string_view());
  if (delimiters.empty()) {
    return entry;
  }
  entry = Trimmed(entry);
  if (!entry.empty() && entry.front() == '*') {
    entry = Trimmed(entry.substr(1));
  }
  const size_t cut = entry.find_first_of(delimiters);
  return Trimmed(cut == std::string_view::npos ? entry : entry.substr(0, cut));
}

inline std::string Merged(std::string_view switch_name,
                          std::string_view existing,
                          std::string_view features,
                          std::string_view opposite_switch,
                          std::string_view opposite_existing) {
  std::vector<std::string_view> merged = Entries(existing);
  const std::vector<std::string_view> opposite =
      opposite_switch.empty() ? std::vector<std::string_view>()
                              : Entries(opposite_existing);
  for (const std::string_view feature : Entries(features)) {
    const std::string_view name = FeatureName(switch_name, feature);
    const bool present = std::any_of(
        merged.begin(), merged.end(), [switch_name, name](std::string_view kept) {
          return FeatureName(switch_name, kept) == name;
        });
    const bool overridden = std::any_of(
        opposite.begin(), opposite.end(),
        [opposite_switch, name](std::string_view other) {
          return FeatureName(opposite_switch, other) == name;
        });
    if (!present && !overridden) {
      merged.push_back(feature);
    }
  }
  std::string joined;
  for (const std::string_view entry : merged) {
    if (!joined.empty()) {
      joined.push_back(',');
    }
    joined.append(entry);
  }
  return joined;
}

inline std::string Merged(std::string_view switch_name,
                          std::string_view existing,
                          std::string_view features) {
  return Merged(switch_name, existing, features, std::string_view(),
                std::string_view());
}

}

#endif
