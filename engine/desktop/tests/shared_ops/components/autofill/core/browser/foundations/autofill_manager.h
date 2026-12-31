#pragma once
#include <vector>
#include "base/memory/weak_ptr.h"
#include "components/autofill/core/browser/foundations/autofill_driver.h"
#include "components/autofill/core/common/unique_ids.h"
namespace autofill {
class AutofillManager {
 public:
  enum class LifecycleState { kInactive, kActive, kPendingReset, kPendingDeletion };
  class Observer {
   public:
    virtual ~Observer() = default;
    virtual void OnAutofillManagerStateChanged(AutofillManager&, LifecycleState, LifecycleState) {}
    virtual void OnBeforeFocusOnFormField(AutofillManager&, FormGlobalId, FieldGlobalId) {}
    virtual void OnBeforeAskForValuesToFill(AutofillManager&, FormGlobalId, FieldGlobalId, const FormData&) {}
    virtual void OnBeforeFocusOnNonFormField(AutofillManager&) {}
  };
  explicit AutofillManager(AutofillDriver* driver = nullptr) : driver_(driver) {}
  AutofillDriver& driver() { return *driver_; }
  base::WeakPtr<AutofillManager> GetWeakPtr() { return weak_factory_.GetWeakPtr(); }
  void NotifyFocus(FieldGlobalId field) { for (auto* o : observers_) o->OnBeforeFocusOnFormField(*this, {}, field); }
  void NotifyBlur() { for (auto* o : observers_) o->OnBeforeFocusOnNonFormField(*this); }
  void NotifyStateChanged(LifecycleState prev, LifecycleState next) { for (auto* o : observers_) o->OnAutofillManagerStateChanged(*this, prev, next); }
  AutofillDriver* driver_ = nullptr;
  std::vector<Observer*> observers_;
  base::WeakPtrFactory<AutofillManager> weak_factory_{this};
};
}
