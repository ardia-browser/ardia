#pragma once
#include <map>
#include "components/autofill/core/browser/foundations/autofill_manager.h"
namespace content { class WebContents; }
namespace autofill {
class ContentAutofillClient {
 public:
  static ContentAutofillClient* FromWebContents(content::WebContents* wc) {
    auto it = Clients().find(wc);
    return it == Clients().end() ? nullptr : it->second;
  }
  static std::map<content::WebContents*, ContentAutofillClient*>& Clients() {
    static std::map<content::WebContents*, ContentAutofillClient*> map;
    return map;
  }
  AutofillManager* manager_ = nullptr;
};
}
