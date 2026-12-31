#pragma once
#include <cstdint>
#include <map>
#include "components/blocked_content/url_list_manager.h"
namespace content { class WebContents; }
namespace blocked_content {
class PopupBlockerTabHelper {
 public:
  static PopupBlockerTabHelper* FromWebContents(content::WebContents*) { return nullptr; }
  UrlListManager* manager() { return &manager_; }
  const std::map<int32_t, int>& GetBlockedPopupRequests() const { return blocked_; }
  UrlListManager manager_;
  std::map<int32_t, int> blocked_;
};
}
