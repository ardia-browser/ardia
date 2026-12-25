#include "ardia/desktop/ac_desktop_extension_requests.h"

#include <memory>
#include <optional>
#include <utility>

#include "ardia/core/ac_hooks.h"
#include "ardia/desktop/ac_desktop_tab_observer.h"
#include "base/functional/bind.h"
#include "base/no_destructor.h"
#include "base/scoped_observation.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_collection_observer.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/global_browser_collection.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/web_contents.h"
#include "extensions/common/extension.h"

namespace ardia::desktop {

namespace {

constexpr base::TimeDelta kPopupWait = base::Seconds(10);

DesktopBridgeEventEmitter& Emitter() {
  static base::NoDestructor<DesktopBridgeEventEmitter> emit;
  return *emit;
}

bool AskForPopup(content::WebContents* contents,
                 const std::string& extension_id) {
  DesktopTabObserver* tab =
      contents ? DesktopTabObserver::FromWebContents(contents) : nullptr;
  if (!tab || tab->key().empty() || !Emitter()) {
    return false;
  }
  Emitter().Run(
      base::DictValue()
          .Set("event", "extensionActionPopup")
          .Set("key", tab->key())
          .Set("popup", base::DictValue().Set("extensionId", extension_id)));
  return true;
}

void FailPendingPopup();

class PendingPopup : public BrowserCollectionObserver {
 public:
  PendingPopup(BrowserWindowInterface* browser,
               std::string extension_id,
               ShowPopupCallback done)
      : browser_(browser),
        profile_(browser->GetProfile()),
        extension_id_(std::move(extension_id)),
        done_(std::move(done)) {
    observation_.Observe(GlobalBrowserCollection::GetInstance());
    timeout_.Start(FROM_HERE, kPopupWait, base::BindOnce(&FailPendingPopup));
  }

  bool Matches(const Profile* profile, const std::string& extension_id) const {
    return profile == profile_ && extension_id == extension_id_;
  }
  ShowPopupCallback TakeDone() { return std::move(done_); }

  void OnBrowserClosed(BrowserWindowInterface* browser) override {
    if (browser == browser_) {
      FailPendingPopup();
    }
  }

 private:
  const void* browser_;
  const void* profile_;
  const std::string extension_id_;
  ShowPopupCallback done_;
  base::OneShotTimer timeout_;
  base::ScopedObservation<GlobalBrowserCollection, BrowserCollectionObserver>
      observation_{this};
};

std::unique_ptr<PendingPopup>& Pending() {
  static base::NoDestructor<std::unique_ptr<PendingPopup>> pending;
  return *pending;
}

ShowPopupCallback TakePending() {
  std::unique_ptr<PendingPopup> pending = std::move(Pending());
  return pending ? pending->TakeDone() : ShowPopupCallback();
}

void FailPendingPopup() {
  if (ShowPopupCallback done = TakePending()) {
    std::move(done).Run(nullptr);
  }
}

std::optional<bool> OpenActionPopup(BrowserWindowInterface& browser,
                                    const extensions::Extension& extension,
                                    ShowPopupCallback& callback,
                                    std::string* error) {
  FailPendingPopup();
  Pending() = std::make_unique<PendingPopup>(&browser, extension.id(),
                                             std::move(callback));
  tabs::TabInterface* tab = browser.GetActiveTabInterface();
  if (!AskForPopup(tab ? tab->GetContents() : nullptr, extension.id())) {
    callback = TakePending();
    return std::nullopt;
  }
  return true;
}

}

void InstallDesktopExtensionRequests(DesktopBridgeEventEmitter emit) {
  Emitter() = std::move(emit);
  g_ardia_open_action_popup = &OpenActionPopup;
}

void UninstallDesktopExtensionRequests() {
  if (g_ardia_open_action_popup == &OpenActionPopup) {
    g_ardia_open_action_popup = nullptr;
  }
  Emitter().Reset();
  FailPendingPopup();
}

ShowPopupCallback TakePendingExtensionPopup(Profile* profile,
                                            const std::string& extension_id) {
  return Pending() && Pending()->Matches(profile, extension_id)
             ? TakePending()
             : ShowPopupCallback();
}

}
