#pragma once
namespace content { class WebContents; }
namespace zoom {
class ZoomObserver;
class ZoomController {
 public:
  struct ZoomChangedEventData {
    content::WebContents* web_contents = nullptr;
  };
  static ZoomController* FromWebContents(content::WebContents*) { return nullptr; }
  static double GetZoomLevelForWebContents(content::WebContents*) { return 0.0; }
  void AddObserver(ZoomObserver*) {}
  void RemoveObserver(ZoomObserver*) {}
};
}
