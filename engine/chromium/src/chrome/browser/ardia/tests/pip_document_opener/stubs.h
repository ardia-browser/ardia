#ifndef ARDIA_TESTS_PIP_DOCUMENT_OPENER_STUBS_H_
#define ARDIA_TESTS_PIP_DOCUMENT_OPENER_STUBS_H_

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#define BUILDFLAG(flag) (BUILDFLAG_INTERNAL_##flag())
#define BUILDFLAG_INTERNAL_IS_ANDROID() (0)
#define BUILDFLAG_INTERNAL_IS_MAC() (0)

template <class T, class... Traits>
using raw_ptr = T*;

namespace base {

using OnceClosure = std::function<void()>;

template <class T>
T* Unretained(T* pointer) {
  return pointer;
}

template <class Method, class Target>
OnceClosure BindOnce(Method method, Target* target) {
  return [method, target] { (target->*method)(); };
}

template <class T>
class WeakPtr {
 public:
  WeakPtr() = default;
  WeakPtr(T* value, std::shared_ptr<bool> alive)
      : value_(value), alive_(std::move(alive)) {}
  WeakPtr& operator=(std::nullptr_t) {
    value_ = nullptr;
    alive_.reset();
    return *this;
  }
  explicit operator bool() const { return alive_ && *alive_; }
  T* operator->() const { return value_; }

 private:
  T* value_ = nullptr;
  std::shared_ptr<bool> alive_;
};

}

namespace content {

class Page {};
class WebContents;

class WebContentsObserver {
 public:
  explicit WebContentsObserver(WebContents* web_contents);
  virtual ~WebContentsObserver();
  virtual void PrimaryPageChanged(Page&) {}
  virtual void WebContentsDestroyed() {}

 private:
  friend class WebContents;
  WebContents* web_contents_;
};

class WebContents {
 public:
  explicit WebContents(std::string name) : name(std::move(name)) {}

  ~WebContents() {
    *alive_ = false;
    for (WebContentsObserver* observer : observers_) {
      observer->web_contents_ = nullptr;
    }
  }

  base::WeakPtr<WebContents> GetWeakPtr() { return {this, alive_}; }
  bool HasPictureInPictureVideo() const { return false; }

  void Destroy() {
    std::vector<WebContentsObserver*> notified;
    for (;;) {
      WebContentsObserver* next = nullptr;
      for (WebContentsObserver* observer : observers_) {
        if (std::find(notified.begin(), notified.end(), observer) ==
            notified.end()) {
          next = observer;
          break;
        }
      }
      if (!next) {
        break;
      }
      notified.push_back(next);
      next->WebContentsDestroyed();
    }
    for (WebContentsObserver* observer : observers_) {
      observer->web_contents_ = nullptr;
    }
    observers_.clear();
    *alive_ = false;
    for (auto& release : user_data) {
      release();
    }
    user_data.clear();
  }

  const std::string name;
  std::vector<std::function<void()>> user_data;

 private:
  friend class WebContentsObserver;
  std::shared_ptr<bool> alive_ = std::make_shared<bool>(true);
  std::vector<WebContentsObserver*> observers_;
};

inline WebContentsObserver::WebContentsObserver(WebContents* web_contents)
    : web_contents_(web_contents) {
  web_contents_->observers_.push_back(this);
}

inline WebContentsObserver::~WebContentsObserver() {
  if (web_contents_) {
    auto& observers = web_contents_->observers_;
    observers.erase(std::remove(observers.begin(), observers.end(), this),
                    observers.end());
  }
}

enum class PictureInPictureResult { kSuccess, kNotSupported };

class DocumentPictureInPictureWindowController;
class VideoPictureInPictureWindowController;

class PictureInPictureWindowController {
 public:
  virtual ~PictureInPictureWindowController() = default;
  virtual void Show() = 0;
  virtual void Close(bool should_pause_video) = 0;
  virtual void CloseAndFocusInitiator() = 0;
  virtual void FocusInitiator() = 0;
  virtual WebContents* GetWebContents() = 0;
  virtual WebContents* GetChildWebContents() = 0;

  static DocumentPictureInPictureWindowController*
  GetOrCreateDocumentPictureInPictureController(WebContents* web_contents);
  static VideoPictureInPictureWindowController*
  GetOrCreateVideoPictureInPictureController(WebContents* web_contents);
};

class DocumentPictureInPictureWindowController
    : public PictureInPictureWindowController {
 public:
  virtual void SetChildWebContents(WebContents* child_contents) = 0;
};

class VideoPictureInPictureWindowController
    : public PictureInPictureWindowController {
 public:
  virtual void SetOnWindowCreatedNotifyObserversCallback(
      base::OnceClosure callback) = 0;
};

}

class AutoPictureInPictureTabHelper {
 public:
  static AutoPictureInPictureTabHelper* FromWebContents(content::WebContents*) {
    return nullptr;
  }
  void OnUserClosedWindow() {}
};

class DocumentPipHost {
 public:
  void Close() {}
};

enum class PictureInPictureDisallowedType { kNewWindowClosed };

inline void RecordPictureInPictureDisallowed(PictureInPictureDisallowedType) {}

class PictureInPictureWindowManager {
 public:
  enum class UiBehavior {
    kCloseWindowOnly,
    kCloseWindowAndPauseVideo,
    kCloseWindowAndFocusOpener,
  };

  void EnterPictureInPictureWithController(
      content::PictureInPictureWindowController* pip_window_controller);
  void EnterDocumentPictureInPicture(content::WebContents* parent_web_contents,
                                     content::WebContents* child_web_contents);
  content::PictureInPictureResult EnterVideoPictureInPicture(
      content::WebContents* web_contents);
  bool ExitPictureInPictureViaWindowUi(UiBehavior behavior);
  bool ExitPictureInPicture();
  static void ExitPictureInPictureSoon() {}
  void FocusInitiator();
  bool IsInPictureInPicture() const;
  content::WebContents* GetWebContents() const;
  content::WebContents* GetChildWebContents() const;
  bool IsPictureInPictureDisabled() const;
  void NotifyObserversOnEnterPictureInPicture() {}
  void NotifyObserversOnExitPictureInPicture() {}

 private:
  class VideoWebContentsObserver;
  class DocumentWebContentsObserver;

  void CreateWindowInternal(content::WebContents* web_contents);
  void CloseWindowInternal();
  void DocumentWebContentsDestroyed();
  void MaybeRecordPictureInPictureChanged(bool) {}

  uint32_t number_of_existing_scoped_disallow_picture_in_pictures_ = 0;
  base::WeakPtr<DocumentPipHost> document_pip_host_;
  std::unique_ptr<VideoWebContentsObserver> video_web_contents_observer_;
  std::unique_ptr<DocumentWebContentsObserver> document_web_contents_observer_;
  std::optional<int> opener_display_;
  raw_ptr<content::PictureInPictureWindowController> pip_window_controller_ =
      nullptr;
};

#endif
