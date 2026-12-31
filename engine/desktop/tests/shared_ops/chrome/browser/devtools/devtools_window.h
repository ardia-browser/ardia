#pragma once
#include <map>
namespace content { class WebContents; }
struct DevToolsWindow {
  static inline void (*ardia_devtools_changed)(content::WebContents*) = nullptr;
  static inline std::map<content::WebContents*, DevToolsWindow*> windows;
  static DevToolsWindow* GetInstanceForInspectedWebContents(content::WebContents* tab) {
    return windows.contains(tab) ? windows.at(tab) : nullptr;
  }
  void CloseWindow() { ++closes; }
  int closes = 0;
};
