#pragma once
#include <optional>
#include <vector>
#include "base/values.h"
class BrowserWindowInterface;
class Profile;
namespace ardia::desktop {
class DesktopExtensionWindowsDelegate {
 public:
  Profile* work = nullptr;
  std::optional<std::string> DesktopNameOf(Profile* profile) const {
    if (profile != work) return std::nullopt;
    return "Work";
  }
  BrowserWindowInterface* owned = nullptr;
  int parent = 0;
  bool HostsBrowser(BrowserWindowInterface* browser) { return owned == browser; }
  int ParentOfBrowser(BrowserWindowInterface*) { return parent; }
  std::vector<base::DictValue> events;
  void EmitToApp(std::string_view, base::DictValue event) { events.push_back(std::move(event)); }
};
}
