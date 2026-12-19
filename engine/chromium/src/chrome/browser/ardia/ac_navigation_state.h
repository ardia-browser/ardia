#ifndef CHROME_BROWSER_ARDIA_AC_NAVIGATION_STATE_H_
#define CHROME_BROWSER_ARDIA_AC_NAVIGATION_STATE_H_

#include <algorithm>
#include <cstdint>
#include <optional>
#include <string_view>
#include <utility>
#include <vector>

#include "base/base64.h"
#include "base/pickle.h"
#include "components/sessions/core/serialized_navigation_entry.h"

namespace ardia {

constexpr int kRestoredTabStateVersion = 1;
constexpr int kMaxRestoredTabEntries = 1000;

struct DecodedRestoredTab {
  int selected = 0;
  std::vector<sessions::SerializedNavigationEntry> navigations;
};

inline std::optional<DecodedRestoredTab> DecodeRestoredTabState(
    std::string_view state) {
  if (state.empty()) {
    return std::nullopt;
  }
  std::optional<std::vector<uint8_t>> bytes = base::Base64Decode(state);
  if (!bytes || bytes->empty()) {
    return std::nullopt;
  }
  base::Pickle pickle = base::Pickle::WithUnownedBuffer(*bytes);
  base::PickleIterator it(pickle);
  int version = 0;
  int selected = 0;
  int count = 0;
  if (!it.ReadInt(&version) || version != kRestoredTabStateVersion ||
      !it.ReadInt(&selected) || !it.ReadInt(&count) || count <= 0 ||
      count > kMaxRestoredTabEntries) {
    return std::nullopt;
  }
  DecodedRestoredTab decoded;
  decoded.navigations.reserve(static_cast<size_t>(count));
  for (int i = 0; i < count; ++i) {
    sessions::SerializedNavigationEntry entry;
    if (!entry.ReadFromPickle(&it)) {
      return std::nullopt;
    }
    decoded.navigations.push_back(std::move(entry));
  }
  decoded.selected = std::clamp(selected, 0, count - 1);
  return decoded;
}

}

#endif
