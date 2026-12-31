#pragma once
#include <string_view>
#include <vector>
class Browser;
namespace content { class WebContents; }
namespace ardia {
inline std::vector<int> g_executed_tab_commands;
inline std::vector<int> g_executed_browser_commands;
inline bool g_command_result = true;
inline void FindInPage(content::WebContents*, std::string_view, bool) {}
inline void StopFindingInPage(content::WebContents*, bool) {}
inline void ZoomStepInPage(content::WebContents*, int) {}
inline void SetZoomInPage(content::WebContents*, double) {}
inline void ShowDevTools(content::WebContents*, std::string_view) {}
inline bool OpenBlockedPopup(content::WebContents*, int, bool) { return false; }
inline bool ExecuteChromeCommand(content::WebContents*, int command_id) {
  g_executed_tab_commands.push_back(command_id);
  return g_command_result;
}
inline bool ExecuteChromeCommand(Browser*, int command_id) {
  g_executed_browser_commands.push_back(command_id);
  return g_command_result;
}
}
