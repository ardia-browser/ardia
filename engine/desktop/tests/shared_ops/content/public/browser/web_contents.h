#pragma once
#include "ui/views/widget/widget.h"
#include <cstdint>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <vector>
#include "base/memory/weak_ptr.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/site_instance.h"
#include "content/public/browser/visibility.h"
class Profile;
namespace content {
class WebContentsObserver;
class WebContents {
 public:
  struct CreateParams {
    CreateParams(Profile* p, SiteInstance* si = nullptr) : profile(p), site_instance(si) {}
    Profile* profile;
    SiteInstance* site_instance;
    bool initially_hidden = false;
  };
  static std::unique_ptr<WebContents> Create(const CreateParams& params) {
    auto wc = std::make_unique<WebContents>(params.profile);
    wc->visibility_ = params.initially_hidden ? Visibility::HIDDEN : Visibility::VISIBLE;
    if (params.site_instance) wc->container_ = params.site_instance->container;
    return wc;
  }
  explicit WebContents(Profile* p = nullptr, int id = 100) : profile_(p), tab_id_(id) {}
  ~WebContents();
  Profile* GetBrowserContext() const { return profile_; }
  NavigationController& GetController() { return controller_; }
  RenderFrameHost* GetPrimaryMainFrame() { return &main_frame_; }
  RenderFrameHost* GetFocusedFrame() { return focused_frame_; }
  Visibility GetVisibility() const { return visibility_; }
  bool WasDiscarded() const { return discarded_; }
  bool IsFullscreen() const { return false; }
  auto* GetTopLevelNativeWindow() { return &window_; }
  views::Widget window_;
  bool HasPictureInPictureVideo() const { return pip_video_; }
  bool HasPictureInPictureDocument() const { return pip_document_; }
  bool IsLoading() const { return shows_loading_ui_; }
  bool ShouldShowLoadingUI() const { return shows_loading_ui_; }
  int GetCrashedErrorCode() const { return -139; }
  GURL GetVisibleURL() const { return main_frame_.url_; }
  GURL GetLastCommittedURL() const { return main_frame_.url_; }
  std::u16string GetTitle() const { return title_; }
  std::optional<uint32_t> GetThemeColor() const { return std::nullopt; }
  void UpdateWebContentsVisibility(Visibility v) { visibility_ = v; }
  void DispatchBeforeUnload(bool auto_cancel) { before_unload_calls_.push_back(auto_cancel); }
  void ClosePage() { ++close_page_calls_; }
  void ExitFullscreen(bool) {}
  void Stop() {}
  void SetAudioMuted(bool muted) { audio_muted_ = muted; }
  bool IsAudioMuted() const { return audio_muted_; }
  void Focus() { ++focus_calls_; }
  int focus_calls_ = 0;
  void SetPageFrozen(bool) {}
  std::unique_ptr<WebContents> Clone() {
    if (!allow_clone_) return nullptr;
    auto copy = std::make_unique<WebContents>(profile_, tab_id_ + 1);
    copy->cloned_from_ = this;
    return copy;
  }
  base::WeakPtr<WebContents> GetWeakPtr() { return weak_factory_.GetWeakPtr(); }
  void SetUserData(const void* key, std::shared_ptr<void> data) { user_data_[key] = std::move(data); }
  void* GetUserData(const void* key) const { auto it = user_data_.find(key); return it == user_data_.end() ? nullptr : it->second.get(); }
  void AddObserver(WebContentsObserver* o) { observers_.push_back(o); }
  void RemoveObserver(WebContentsObserver* o);
  Profile* profile_ = nullptr;
  int tab_id_ = 100;
  Visibility visibility_ = Visibility::HIDDEN;
  bool discarded_ = false;
  bool pip_video_ = false;
  bool pip_document_ = false;
  bool shows_loading_ui_ = false;
  std::vector<bool> before_unload_calls_;
  int close_page_calls_ = 0;
  std::u16string title_;
  std::string container_;
  bool allow_clone_ = true;
  bool audio_muted_ = false;
  WebContents* cloned_from_ = nullptr;
  NavigationController controller_;
  RenderFrameHost main_frame_;
  RenderFrameHost* focused_frame_ = &main_frame_;
  std::map<const void*, std::shared_ptr<void>> user_data_;
  std::vector<WebContentsObserver*> observers_;
  base::WeakPtrFactory<WebContents> weak_factory_{this};
};
}
