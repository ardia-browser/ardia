#pragma once
#include <memory>
#include <utility>
#include "content/public/browser/web_contents.h"
#define WEB_CONTENTS_USER_DATA_KEY_DECL() static const int kUserDataKey
#define WEB_CONTENTS_USER_DATA_KEY_IMPL(T) const int T::kUserDataKey = 0
namespace content {
template <typename T>
class WebContentsUserData {
 public:
  explicit WebContentsUserData(WebContents& wc) : wc_(wc) {}
  virtual ~WebContentsUserData() = default;
  template <typename... Args>
  static void CreateForWebContents(WebContents* wc, Args&&... args) {
    if (!FromWebContents(wc)) {
      wc->SetUserData(&T::kUserDataKey, std::shared_ptr<T>(new T(wc, std::forward<Args>(args)...)));
    }
  }
  static T* FromWebContents(WebContents* wc) {
    return wc ? static_cast<T*>(wc->GetUserData(&T::kUserDataKey)) : nullptr;
  }
  WebContents& GetWebContents() { return wc_; }
 private:
  WebContents& wc_;
};
}
