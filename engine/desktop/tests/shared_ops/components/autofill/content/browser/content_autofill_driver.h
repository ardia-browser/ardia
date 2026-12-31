#pragma once
#include <map>
#include "components/autofill/core/browser/foundations/autofill_driver.h"
#include "components/autofill/core/browser/foundations/autofill_manager.h"
namespace content { class RenderFrameHost; }
namespace autofill {
class ContentAutofillDriver : public AutofillDriver {
 public:
  static ContentAutofillDriver* GetForRenderFrameHost(content::RenderFrameHost* rfh) {
    auto it = Drivers().find(rfh);
    return it == Drivers().end() ? nullptr : it->second;
  }
  static std::map<content::RenderFrameHost*, ContentAutofillDriver*>& Drivers() {
    static std::map<content::RenderFrameHost*, ContentAutofillDriver*> map;
    return map;
  }
  bool IsActive() const { return active_; }
  LocalFrameToken GetFrameToken() const override { return frame_token_; }
  AutofillManager& GetAutofillManager() { return manager_; }
  void RendererShouldTriggerSuggestions(FieldGlobalId field, AutofillSuggestionTriggerSource source) override {
    triggered_field_ = field;
    triggered_source_ = source;
    ++trigger_count_;
  }
  bool active_ = true;
  LocalFrameToken frame_token_{7};
  AutofillManager manager_{this};
  FieldGlobalId triggered_field_{};
  AutofillSuggestionTriggerSource triggered_source_ = AutofillSuggestionTriggerSource::kFormControlElementClicked;
  int trigger_count_ = 0;
};
}
