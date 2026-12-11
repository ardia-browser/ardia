#ifndef ARDIA_LINUX_AC_LINUX_LAZY_TABS_H_
#define ARDIA_LINUX_AC_LINUX_LAZY_TABS_H_

#include <algorithm>
#include <cstdint>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/base64.h"
#include "base/pickle.h"
#include "base/strings/utf_string_conversions.h"
#include "base/time/time.h"
#include "base/values.h"
#include "chrome/browser/ui/browser.h"
#include "chrome/browser/ui/browser_tabrestore.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "components/sessions/core/serialized_navigation_entry.h"
#include "components/sessions/core/serialized_user_agent_override.h"
#include "content/public/browser/web_contents.h"
#include "url/gurl.h"

namespace ardiacore::linux_app {

inline constexpr char kLazyTabsCapability[] = "ArdiaShell.lazyTabs";

struct LazyTabHistory {
  int selected = 0;
  std::vector<sessions::SerializedNavigationEntry> entries;
};

inline std::optional<LazyTabHistory> DecodeTabHistory(const std::string& state) {
  std::optional<std::vector<uint8_t>> bytes = base::Base64Decode(state);
  if (!bytes || bytes->empty()) {
    return std::nullopt;
  }
  base::Pickle pickle = base::Pickle::WithUnownedBuffer(*bytes);
  base::PickleIterator it(pickle);
  int version = 0;
  int selected = 0;
  int count = 0;
  if (!it.ReadInt(&version) || version != 1 || !it.ReadInt(&selected) ||
      !it.ReadInt(&count) || count <= 0 || count > 1000) {
    return std::nullopt;
  }
  LazyTabHistory history;
  for (int i = 0; i < count; ++i) {
    sessions::SerializedNavigationEntry entry;
    if (!entry.ReadFromPickle(&it)) {
      return std::nullopt;
    }
    history.entries.push_back(std::move(entry));
  }
  history.selected = std::clamp(selected, 0, count - 1);
  return history;
}

inline std::optional<LazyTabHistory> LazyTabHistoryFrom(
    const base::DictValue& args) {
  std::optional<LazyTabHistory> history;
  const std::string* state = args.FindString("state");
  if (state && !state->empty()) {
    history = DecodeTabHistory(*state);
  } else if (const std::string* url = args.FindString("url")) {
    GURL page(*url);
    if (page.is_valid()) {
      sessions::SerializedNavigationEntry entry;
      entry.set_index(0);
      entry.set_virtual_url(page);
      history.emplace();
      history->entries.push_back(std::move(entry));
    }
  }
  const std::string* title = args.FindString("title");
  if (history && title && !title->empty()) {
    history->entries[history->selected].set_title(base::UTF8ToUTF16(*title));
  }
  return history;
}

inline content::WebContents* AddLazyTab(Browser* browser,
                                        const LazyTabHistory& history) {
  return chrome::AddRestoredTab(
      browser, history.entries, browser->GetTabStripModel()->count(),
      history.selected, std::string(), std::nullopt, false, false,
      base::TimeTicks::Now(), base::Time::Now(), nullptr,
      sessions::SerializedUserAgentOverride(), {}, false, std::nullopt,
      chrome::RestoredTabLoadPolicy::kDeferUntilActivation);
}

}

#endif
