#pragma once
#include "components/zoom/zoom_controller.h"
namespace zoom {
class ZoomObserver {
 public:
  virtual ~ZoomObserver() = default;
  virtual void OnZoomChanged(const ZoomController::ZoomChangedEventData&) {}
  virtual void OnZoomControllerDestroyed(ZoomController*) {}
};
}
