#pragma once
namespace content { class WebContents; }
namespace find_in_page {
class FindTabHelper;
class FindResultObserver {
 public:
  virtual ~FindResultObserver() = default;
  virtual void OnFindResultAvailable(content::WebContents*) {}
  virtual void OnFindTabHelperDestroyed(FindTabHelper*) {}
};
}
