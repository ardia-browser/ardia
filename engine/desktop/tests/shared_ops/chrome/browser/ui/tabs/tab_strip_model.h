#pragma once
#include <memory>
#include <vector>
#include "content/public/browser/web_contents.h"
class TabStripModel {
 public:
  static constexpr int kNoTab = -1;
  int count() const { return static_cast<int>(tabs_.size()); }
  int active_index() const { return active_index_; }
  void InsertWebContentsAt(int index, std::unique_ptr<content::WebContents> wc, int add_types) {
    if (index < 0 || index > count()) index = count();
    tabs_.insert(tabs_.begin() + index, std::move(wc));
    if (add_types & 1) active_index_ = index;
  }
  int GetIndexOfWebContents(const content::WebContents* wc) const {
    for (int i = 0; i < count(); ++i) {
      if (tabs_[static_cast<size_t>(i)].get() == wc) return i;
    }
    return kNoTab;
  }
  content::WebContents* GetActiveWebContents() { return count() ? tabs_[active_index_].get() : nullptr; }
  void ActivateTabAt(int index) { active_index_ = index; ++activate_calls_; }
  std::vector<std::unique_ptr<content::WebContents>> tabs_;
  int active_index_ = 0;
  int activate_calls_ = 0;
};
