#pragma once
#include <map>
#include <string>
#include "base/auto_reset.h"
#include "chrome/browser/ui/browser.h"
#include "content/public/browser/web_contents.h"
namespace ardia::desktop {
class DesktopExtensionWindowsDelegate;
void InstallDesktopHostHooks(DesktopExtensionWindowsDelegate&);
void UninstallDesktopHostHooks();
class DesktopHostCore {
 public:
  static Browser* BrowserOf(content::WebContents* wc) {
    auto it = Browsers().find(wc);
    return it == Browsers().end() ? nullptr : it->second;
  }
  static std::map<content::WebContents*, Browser*>& Browsers() {
    static std::map<content::WebContents*, Browser*> map;
    return map;
  }
  content::WebContents* FindTab(const std::string& key) const {
    auto it = tabs_.find(key);
    return it == tabs_.end() ? nullptr : it->second;
  }
  void SetTab(const std::string& key, content::WebContents* wc) { tabs_[key] = wc; }
  base::AutoReset<bool> ScopedCreatingTab() { return base::AutoReset<bool>(&creating_tab_, true); }
  bool creating_tab() const { return creating_tab_; }
  std::map<std::string, content::WebContents*> tabs_;
  bool creating_tab_ = false;
};
}
