#pragma once
#include "components/autofill/core/common/aliases.h"
#include "components/autofill/core/common/unique_ids.h"
namespace autofill {
class AutofillDriver {
 public:
  virtual ~AutofillDriver() = default;
  virtual LocalFrameToken GetFrameToken() const = 0;
  virtual void RendererShouldTriggerSuggestions(FieldGlobalId, AutofillSuggestionTriggerSource) = 0;
};
}
