#pragma once
#include <algorithm>
#include "base/process/kill.h"
#include "content/public/browser/media_player_id.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/window_open_disposition.h"
namespace content {
class MediaSession;
class NavigationEntry;
class NavigationHandle;
struct PrunedDetails {};
struct Referrer {};
class RenderFrameHost;
class RenderWidgetHost;
class WebContentsObserver {
 public:
  explicit WebContentsObserver(WebContents* wc) : wc_(wc) { if (wc_) wc_->AddObserver(this); }
  virtual ~WebContentsObserver() { if (wc_) wc_->RemoveObserver(this); }
  virtual void OnVisibilityChanged(Visibility) {}
  virtual void DidStartNavigation(NavigationHandle*) {}
  virtual void DidFinishNavigation(NavigationHandle*) {}
  virtual void DidOpenRequestedURL(WebContents*, RenderFrameHost*, const GURL&, const Referrer&,
                                   WindowOpenDisposition, ui::PageTransition, bool, bool) {}
  virtual void DidStartLoading() {}
  virtual void DidStopLoading() {}
  virtual void LoadProgressChanged(double) {}
  virtual void TitleWasSet(NavigationEntry*) {}
  virtual void DidChangeThemeColor() {}
  virtual void DidChangeVisibleSecurityState() {}
  virtual void NavigationListPruned(const PrunedDetails&) {}
  virtual void NavigationEntriesDeleted() {}
  virtual void OnAudioStateChanged(bool) {}
  virtual void DidUpdateAudioMutingState(bool) {}
  virtual void MediaPictureInPictureChanged(bool) {}
  virtual void MediaSessionCreated(MediaSession*) {}
  struct MediaPlayerInfo { bool has_video = false; bool has_audio = false; };
  enum class MediaStoppedReason { kUnspecified };
  virtual void MediaStartedPlaying(const MediaPlayerInfo&, const MediaPlayerId&) {}
  virtual void MediaStoppedPlaying(const MediaPlayerInfo&, const MediaPlayerId&, MediaStoppedReason) {}
  virtual void MediaMetadataChanged(const MediaPlayerInfo&, const MediaPlayerId&) {}
  virtual void MediaDestroyed(const MediaPlayerId&) {}
  virtual void OnWebContentsFocused(RenderWidgetHost*) {}
  virtual void PrimaryMainFrameRenderProcessGone(base::TerminationStatus) {}
  virtual void WasDiscarded() {}
  virtual void OnPageScaleFactorChanged(float) {}
  virtual void DidToggleFullscreenModeForTab(bool, bool) {}
  virtual void WebContentsDestroyed() {}
  virtual void BeforeUnloadFired(bool) {}
  virtual void RenderFrameCreated(RenderFrameHost*) {}
  virtual void RenderFrameHostChanged(RenderFrameHost*, RenderFrameHost*) {}
  WebContents* web_contents() const { return wc_; }
  void ClearWebContents() { wc_ = nullptr; }
 private:
  WebContents* wc_ = nullptr;
};
inline void WebContents::RemoveObserver(WebContentsObserver* o) {
  observers_.erase(std::remove(observers_.begin(), observers_.end(), o), observers_.end());
}
}
