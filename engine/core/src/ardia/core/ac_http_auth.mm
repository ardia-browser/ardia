#include "ardia/core/ac_http_auth.h"

#import <Foundation/Foundation.h>

#include <map>
#include <memory>

#include "base/functional/bind.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/strings/sys_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "chrome/browser/ui/login/login_handler.h"
#include "components/strings/grit/components_strings.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_observer.h"
#include "ardia/core/ac_browser.h"
#include "ui/base/l10n/l10n_util.h"
#include "ui/strings/grit/ui_strings.h"

namespace ardiacore {

namespace {

class HttpAuthAsk;

std::map<LoginHandler*, std::unique_ptr<HttpAuthAsk>>& Live() {
  static base::NoDestructor<std::map<LoginHandler*, std::unique_ptr<HttpAuthAsk>>> live;
  return *live;
}

class HttpAuthAsk : public content::WebContentsObserver {
 public:
  HttpAuthAsk(LoginHandler* handler,
              const std::u16string& authority,
              const std::u16string& explanation)
      : content::WebContentsObserver(handler->web_contents()),
        handler_(handler),
        authority_(authority),
        explanation_(explanation) {
    static int last_id = 0;
    id_ = ++last_id;
  }

  int id() const { return id_; }
  LoginHandler* handler() const { return handler_; }
  base::WeakPtr<HttpAuthAsk> GetWeakPtr() { return weak_factory_.GetWeakPtr(); }

  void AnnounceIfVisible() {
    if (announced_ || !web_contents() ||
        web_contents()->GetVisibility() != content::Visibility::VISIBLE) {
      return;
    }
    announced_ = true;
    HostHttpAuth(web_contents(), State(true));
  }

  void Withdraw() {
    if (announced_ && web_contents()) {
      HostHttpAuth(web_contents(), State(false));
    }
  }

  void OnVisibilityChanged(content::Visibility visibility) override {
    if (visibility == content::Visibility::VISIBLE) {
      AnnounceIfVisible();
    }
  }

 private:
  NSDictionary* State(bool open) const {
    if (!open) {
      return @{@"id" : @(id_), @"open" : @NO};
    }
    return @{
      @"id" : @(id_),
      @"open" : @YES,
      @"proxy" : @(handler_->auth_info().is_proxy),
      @"title" : base::SysUTF16ToNSString(l10n_util::GetStringUTF16(IDS_LOGIN_DIALOG_TITLE)),
      @"authority" : base::SysUTF16ToNSString(authority_),
      @"explanation" : base::SysUTF16ToNSString(explanation_),
      @"usernameLabel" :
          base::SysUTF16ToNSString(l10n_util::GetStringUTF16(IDS_LOGIN_DIALOG_USERNAME_FIELD)),
      @"passwordLabel" :
          base::SysUTF16ToNSString(l10n_util::GetStringUTF16(IDS_LOGIN_DIALOG_PASSWORD_FIELD)),
      @"signInLabel" :
          base::SysUTF16ToNSString(l10n_util::GetStringUTF16(IDS_LOGIN_DIALOG_OK_BUTTON_LABEL)),
      @"cancelLabel" : base::SysUTF16ToNSString(l10n_util::GetStringUTF16(IDS_APP_CANCEL)),
    };
  }

  LoginHandler* handler_;
  std::u16string authority_;
  std::u16string explanation_;
  int id_;
  bool announced_ = false;
  base::WeakPtrFactory<HttpAuthAsk> weak_factory_{this};
};

LoginHandler* Take(int auth_id) {
  for (auto it = Live().begin(); it != Live().end(); ++it) {
    if (it->second->id() == auth_id) {
      LoginHandler* handler = it->first;
      Live().erase(it);
      return handler;
    }
  }
  return nullptr;
}

}

bool HandleHttpAuth(LoginHandler* handler,
                    const std::u16string& authority,
                    const std::u16string& explanation) {
  if (!handler || !handler->web_contents() || !HostTakesHttpAuth() ||
      !WindowHost::ForContents(handler->web_contents())) {
    return false;
  }
  auto ask = std::make_unique<HttpAuthAsk>(handler, authority, explanation);
  base::WeakPtr<HttpAuthAsk> weak = ask->GetWeakPtr();
  Live()[handler] = std::move(ask);
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<HttpAuthAsk> ask) {
                       if (ask) {
                         ask->AnnounceIfVisible();
                       }
                     },
                     weak));
  return true;
}

void HttpAuthGone(LoginHandler* handler) {
  auto it = Live().find(handler);
  if (it == Live().end()) {
    return;
  }
  std::unique_ptr<HttpAuthAsk> ask = std::move(it->second);
  Live().erase(it);
  ask->Withdraw();
}

void AnswerHttpAuth(int auth_id, NSString* username, NSString* password) {
  if (LoginHandler* handler = Take(auth_id)) {
    handler->SetAuth(base::SysNSStringToUTF16(username ?: @""),
                     base::SysNSStringToUTF16(password ?: @""));
  }
}

void CancelHttpAuth(int auth_id) {
  if (LoginHandler* handler = Take(auth_id)) {
    handler->CancelAuth(true);
  }
}

}
