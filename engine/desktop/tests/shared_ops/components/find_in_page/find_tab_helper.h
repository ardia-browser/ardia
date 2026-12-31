#pragma once
#include "components/find_in_page/find_notification_details.h"
#include "components/find_in_page/find_result_observer.h"
namespace content { class WebContents; }
namespace find_in_page {
class FindTabHelper {
 public:
  static FindTabHelper* FromWebContents(content::WebContents*) { return nullptr; }
  void AddObserver(FindResultObserver*) {}
  void RemoveObserver(FindResultObserver*) {}
  const FindNotificationDetails& find_result() const { return details_; }
  FindNotificationDetails details_;
};
}
