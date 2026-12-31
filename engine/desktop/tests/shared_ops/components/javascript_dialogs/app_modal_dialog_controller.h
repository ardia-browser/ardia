#pragma once
#include <cassert>
namespace content { class WebContents; }
namespace javascript_dialogs {
struct AppModalDialogController {
  content::WebContents* contents;
  content::WebContents* web_contents() const { return contents; }
};
struct AppModalDialogObserver {
  static inline AppModalDialogObserver* installed = nullptr;
  AppModalDialogObserver() { assert(!installed); installed = this; }
  virtual ~AppModalDialogObserver() = default;
  virtual void Notify(AppModalDialogController* dialog) = 0;
};
}
