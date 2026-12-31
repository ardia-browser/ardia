#pragma once
#include "base/callback_list.h"
#include "base/functional/callback.h"
namespace content { class WebContents; }
class RecentlyAudibleHelper {
 public:
  static RecentlyAudibleHelper* FromWebContents(content::WebContents*) { return nullptr; }
  base::CallbackListSubscription RegisterRecentlyAudibleChangedCallback(base::RepeatingCallback<void(bool)>) {
    return {};
  }
};
