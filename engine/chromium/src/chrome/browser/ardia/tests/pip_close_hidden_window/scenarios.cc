#include <cstdio>
#include <functional>
#include <memory>
#include <string>
#include <utility>

#define FROM_HERE 0

namespace base {

struct TimeDelta {
  int ms = 0;
  bool is_positive() const { return ms > 0; }
};

template <class T>
T* Unretained(T* pointer) {
  return pointer;
}

template <class Method, class T>
std::function<void()> BindOnce(Method method, T* object) {
  return [method, object] { (object->*method)(); };
}

class OneShotTimer {
 public:
  bool IsRunning() const { return running_; }
  void Stop() { running_ = false; }
  void Start(int, TimeDelta, std::function<void()> task) {
    running_ = true;
    task_ = std::move(task);
  }
  void Fire() {
    running_ = false;
    task_();
  }

 private:
  bool running_ = false;
  std::function<void()> task_;
};

}

namespace views {

class Widget {
 public:
  virtual ~Widget() = default;

  bool on_screen = false;
  bool cached_visible = false;
  bool notifications_arrive = true;

  bool IsVisible() const { return cached_visible; }
  void ShowInactive() {
    on_screen = true;
    if (notifications_arrive) {
      cached_visible = true;
    }
  }
  void Hide() {
    on_screen = false;
    if (notifications_arrive) {
      cached_visible = false;
    }
  }
  virtual void OnNativeWidgetDestroyed() {
    on_screen = false;
    cached_visible = false;
  }
};

}

namespace content {

class VideoOverlayWindow {
 public:
  virtual ~VideoOverlayWindow() = default;
  virtual void ShowInactive() = 0;
  virtual void Hide() = 0;
  virtual bool IsVisible() const = 0;
};

class VideoPictureInPictureWindowControllerImpl {
 public:
  void Close(bool should_pause_video) {
    if (!window_ || !window_->IsVisible())
      return;

    window_->Hide();
    CloseInternal(should_pause_video);
  }

  void OnWindowDestroyed(bool should_pause_video) {
    window_ = nullptr;
    CloseInternal(should_pause_video);
  }

  void CloseInternal(bool) {
    if (!active_session_) {
      return;
    }
    active_session_ = false;
    tab_has_picture_in_picture_video = false;
  }

  void StartSession(VideoOverlayWindow* window) {
    window_ = window;
    active_session_ = true;
    tab_has_picture_in_picture_video = true;
    window_->ShowInactive();
  }

  VideoOverlayWindow* window_ = nullptr;
  bool active_session_ = false;
  bool tab_has_picture_in_picture_video = false;
};

}

class VideoOverlayWindowViews : public content::VideoOverlayWindow,
                                public views::Widget {
 public:
  void ShowInactive() override { views::Widget::ShowInactive(); }
  void Hide() override { views::Widget::Hide(); }
  bool IsVisible() const override { return views::Widget::IsVisible(); }

 protected:
  content::VideoPictureInPictureWindowControllerImpl* controller_ = nullptr;
};

namespace {

constexpr base::TimeDelta kHideFade{70};
constexpr base::TimeDelta kCloseFade{100};

struct FadeAnimator {
  void CancelAndReset() {}
};

struct NativeWindow {};

struct PictureInPictureWindowManager {
  static PictureInPictureWindowManager* GetInstance() {
    static PictureInPictureWindowManager manager;
    return &manager;
  }
  template <class Window>
  void OnPictureInPictureWindowHidden(Window*) {}
};

void ResetArdiaPictureInPictureFade(NativeWindow) {}
void FadeOutArdiaPictureInPicture(NativeWindow, base::TimeDelta) {}

}

class ArdiaVideoOverlayWindow : public VideoOverlayWindowViews {
 public:
  explicit ArdiaVideoOverlayWindow(
      content::VideoPictureInPictureWindowControllerImpl* controller) {
    controller_ = controller;
  }

  void ShowInactive() override;
#ifdef ARDIA_WINDOW_OVERRIDES_IS_VISIBLE
  bool IsVisible() const override;
#endif
  void Hide() override;
  void OnNativeWidgetDestroyed() override;

  void FinishHide();

  base::TimeDelta ac_hide_fade_;
  base::OneShotTimer ac_hide_timer_;
  bool ac_shown_ = false;

 private:
  NativeWindow GetNativeWindow() { return {}; }
  void SetVisibilityChangedAnimationsEnabled(bool) {}
  void SetOpacity(float) {}
  void SavePendingBounds() {}
  void RemoveOverlayViewIfExists() {}
  void MaybeUnregisterFrameSinkHierarchy() {}

  std::unique_ptr<FadeAnimator> fade_animator_ =
      std::make_unique<FadeAnimator>();
};

#include "ardia_window_methods.inc"

namespace {

int failures = 0;

void Expect(bool ok, const std::string& scenario, const std::string& what) {
  if (!ok) {
    ++failures;
    std::printf("FAIL %s: %s\n", scenario.c_str(), what.c_str());
  }
}

struct Pip {
  content::VideoPictureInPictureWindowControllerImpl controller;
  ArdiaVideoOverlayWindow window{&controller};
};

void ExpectClosed(const Pip& pip, const std::string& scenario) {
  Expect(!pip.window.on_screen, scenario,
         "Close() left the video window on screen");
  Expect(!pip.controller.tab_has_picture_in_picture_video, scenario,
         "Close() left the tab marked as playing in picture-in-picture");
}

void WindowShown() {
  Pip pip;
  pip.controller.StartSession(&pip.window);
  Expect(pip.window.on_screen, "window shown", "the window isn't on screen");
  pip.controller.Close(false);
  ExpectClosed(pip, "window shown");
}

void CachedVisibilityNeverArrived() {
  Pip pip;
  pip.window.notifications_arrive = false;
  pip.controller.StartSession(&pip.window);
  Expect(pip.window.on_screen && !pip.window.cached_visible,
         "visibility never arrived",
         "the scenario needs a window that is up while the widget says it is "
         "hidden");
  pip.controller.Close(false);
  ExpectClosed(pip, "visibility never arrived");
}

void AppHiddenWithCommandH() {
  Pip pip;
  pip.controller.StartSession(&pip.window);
  pip.window.on_screen = false;
  pip.window.cached_visible = false;
  pip.controller.Close(false);
  ExpectClosed(pip, "app hidden");
}

void WindowDestroyed() {
  Pip pip;
  pip.window.notifications_arrive = false;
  pip.controller.StartSession(&pip.window);
  pip.window.OnNativeWidgetDestroyed();
  Expect(!pip.window.IsVisible(), "window destroyed",
         "a destroyed window still says it is visible");
  Expect(!pip.controller.tab_has_picture_in_picture_video, "window destroyed",
         "the controller wasn't told the window is gone");
}

void CloseTwice() {
  Pip pip;
  pip.controller.StartSession(&pip.window);
  pip.window.ac_hide_fade_ = kCloseFade;
  pip.controller.Close(false);
  Expect(pip.window.on_screen, "close twice",
         "the window left before its fade ended");
  Expect(!pip.controller.tab_has_picture_in_picture_video, "close twice",
         "the first Close() left the session open");
  pip.controller.Close(false);
  pip.window.ac_hide_timer_.Fire();
  ExpectClosed(pip, "close twice");
  Expect(!pip.window.IsVisible(), "close twice",
         "a hidden window still says it is visible");
}

void ShownAgainAfterClose() {
  Pip pip;
  pip.window.notifications_arrive = false;
  pip.controller.StartSession(&pip.window);
  pip.controller.Close(false);
  ExpectClosed(pip, "shown again after close");
  pip.controller.StartSession(&pip.window);
  Expect(pip.window.IsVisible(), "shown again after close",
         "a window that was shown again says it is hidden");
  pip.controller.Close(false);
  ExpectClosed(pip, "shown again after close, closed again");
}

}

int main() {
  WindowShown();
  CachedVisibilityNeverArrived();
  AppHiddenWithCommandH();
  WindowDestroyed();
  CloseTwice();
  ShownAgainAfterClose();
  if (failures) {
    std::printf("%d scenario checks failed\n", failures);
    return 1;
  }
  std::printf("pip close scenarios passed\n");
  return 0;
}
