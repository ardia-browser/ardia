#pragma once
#include "chrome/browser/resource_coordinator/lifecycle_unit_state.mojom.h"
namespace content { class WebContents; }
namespace resource_coordinator {
struct TabLifecycleUnitExternal {
  static inline bool available = false;
  static inline bool (*discard)(content::WebContents*) = nullptr;
  static TabLifecycleUnitExternal* FromWebContents(content::WebContents* contents) {
    static TabLifecycleUnitExternal unit;
    unit.contents_ = contents;
    return available ? &unit : nullptr;
  }
  bool DiscardTab(::mojom::LifecycleUnitDiscardReason) { return discard && discard(contents_); }
  content::WebContents* contents_ = nullptr;
};
}
