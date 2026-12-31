#pragma once
#include "url/gurl.h"
namespace gfx { class Image; }
namespace favicon {
class FaviconDriver;
class FaviconDriverObserver {
 public:
  enum NotificationIconType { NON_TOUCH_16_DIP };
  virtual ~FaviconDriverObserver() = default;
  virtual void OnFaviconUpdated(FaviconDriver*, NotificationIconType, const GURL&, bool, const gfx::Image&) {}
};
class FaviconDriver {
 public:
  void AddObserver(FaviconDriverObserver*) {}
  void RemoveObserver(FaviconDriverObserver*) {}
};
}
