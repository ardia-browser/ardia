#pragma once
#include <memory>
#include <optional>
#include <string>
#include <vector>
#include "base/time/time.h"
#include "chrome/browser/ui/browser.h"
#include "components/sessions/core/serialized_navigation_entry.h"
#include "components/sessions/core/serialized_user_agent_override.h"
#include "content/public/browser/web_contents.h"
namespace chrome {
inline int g_add_restored_tab_calls = 0;
inline int g_add_restored_tab_selected = -1;
inline bool g_add_restored_tab_foreground = false;
inline bool g_add_restored_tab_succeeds = true;
inline content::WebContents* AddRestoredTab(
    Browser* browser,
    const std::vector<sessions::SerializedNavigationEntry>& navs,
    int index,
    int selected,
    const std::string&,
    std::optional<int>,
    bool select,
    bool,
    base::TimeTicks,
    base::Time,
    void*,
    const sessions::SerializedUserAgentOverride&,
    std::vector<int>,
    bool,
    std::optional<int>) {
  ++g_add_restored_tab_calls;
  g_add_restored_tab_selected = selected;
  g_add_restored_tab_foreground = select;
  if (!g_add_restored_tab_succeeds || navs.empty()) return nullptr;
  auto wc = std::make_unique<content::WebContents>(browser->GetProfile(), 200 + g_add_restored_tab_calls);
  content::WebContents* raw = wc.get();
  browser->GetTabStripModel()->InsertWebContentsAt(index, std::move(wc), select ? 1 : 0);
  return raw;
}
}
