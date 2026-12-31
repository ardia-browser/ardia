#pragma once
namespace content { class WebContents; }
class PictureInPictureWindowManager {
 public:
  static PictureInPictureWindowManager* GetInstance() {
    static PictureInPictureWindowManager instance;
    return &instance;
  }
  content::WebContents* GetWebContents() const { return active_; }
  content::WebContents* GetChildWebContents() const { return child_; }
  content::WebContents* child_ = nullptr;
  void ExitPictureInPicture() { ++exit_calls_; active_ = nullptr; }
  content::WebContents* active_ = nullptr;
  int exit_calls_ = 0;
};
