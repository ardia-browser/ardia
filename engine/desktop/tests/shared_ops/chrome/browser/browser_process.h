#pragma once
#include "chrome/browser/profiles/profile_manager.h"
class BrowserProcess {
 public:
  ProfileManager* profile_manager() { return &manager_; }
  ProfileManager manager_;
};
inline BrowserProcess* g_browser_process = nullptr;
