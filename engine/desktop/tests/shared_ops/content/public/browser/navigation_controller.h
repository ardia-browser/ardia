#pragma once
#include <memory>
#include <vector>
#include "content/public/browser/navigation_entry.h"
#include "ui/base/page_transition_types.h"
#include "url/gurl.h"
namespace content {
enum class RestoreType { kRestored };
enum class ReloadType { NORMAL, BYPASSING_CACHE };
class NavigationController {
 public:
  int GetEntryCount() const { return 0; }
  NavigationEntry* GetLastCommittedEntry() const { return nullptr; }
  struct LoadURLParams {
    explicit LoadURLParams(GURL u) : url(std::move(u)) {}
    GURL url;
    ui::PageTransition transition_type = ui::PAGE_TRANSITION_AUTO_TOPLEVEL;
    bool has_user_gesture = false;
    bool should_replace_current_entry = false;
  };
  void LoadURLWithParams(const LoadURLParams&) {}
  bool CanGoBack() const { return false; }
  void GoBack() {}
  bool CanGoForward() const { return false; }
  void GoForward() {}
  bool CanGoToOffset(int) const { return false; }
  void GoToOffset(int) {}
  void Reload(ReloadType, bool) {}
  void LoadIfNecessary() { ++load_if_necessary_calls; }
  void Restore(int selected, RestoreType, std::vector<std::unique_ptr<NavigationEntry>>* entries) {
    restored_selected = selected;
    restored_count = static_cast<int>(entries->size());
  }
  int load_if_necessary_calls = 0;
  int restored_selected = -1;
  int restored_count = 0;
};
}
