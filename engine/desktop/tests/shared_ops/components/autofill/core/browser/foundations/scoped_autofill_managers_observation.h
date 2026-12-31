#pragma once
#include "components/autofill/content/browser/content_autofill_client.h"
namespace autofill {
class ScopedAutofillManagersObservation {
 public:
  enum class InitializationPolicy { kObservePreexistingManagers };
  explicit ScopedAutofillManagersObservation(AutofillManager::Observer* obs) : obs_(obs) {}
  void Observe(ContentAutofillClient* client, InitializationPolicy) {
    if (client && client->manager_) client->manager_->observers_.push_back(obs_);
  }
 private:
  AutofillManager::Observer* obs_;
};
}
