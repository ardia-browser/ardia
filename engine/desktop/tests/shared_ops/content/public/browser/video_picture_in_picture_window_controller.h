#pragma once
#include "chrome/browser/ui/views/overlay/video_overlay_window_views.h"
namespace content {
class WebContents;
struct PictureInPictureWindowController {
  static PictureInPictureWindowController* GetOrCreateVideoPictureInPictureController(WebContents*) {
    static PictureInPictureWindowController instance;
    return &instance;
  }
  VideoOverlayWindowViews* GetWindowForTesting() { return &window; }
  VideoOverlayWindowViews window;
};
}
