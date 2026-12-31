#pragma once
#include <map>
#include <vector>
class Browser;
namespace content { class WebContents; }
class ExclusiveAccessManager {
 public:
  static ExclusiveAccessManager* From(Browser* browser) {
    auto it = Managers().find(browser);
    return it == Managers().end() ? nullptr : it->second;
  }
  static std::map<Browser*, ExclusiveAccessManager*>& Managers() {
    static std::map<Browser*, ExclusiveAccessManager*> map;
    return map;
  }
  void OnTabDeactivated(content::WebContents* wc) { deactivated_.push_back(wc); }
  std::vector<content::WebContents*> deactivated_;
};
