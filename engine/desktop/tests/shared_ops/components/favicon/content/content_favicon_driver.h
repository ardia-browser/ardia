#pragma once
#include "components/favicon/core/favicon_driver_observer.h"
namespace content { class WebContents; }
namespace favicon {
class ContentFaviconDriver : public FaviconDriver {
 public:
  static ContentFaviconDriver* FromWebContents(content::WebContents*) { return nullptr; }
};
}
