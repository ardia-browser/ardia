#include "ardia/core/ac_browser.h"

#import <AppKit/AppKit.h>

#include "base/scoped_observation.h"
#include "chrome/browser/media/webrtc/media_capture_devices_dispatcher.h"
#include "chrome/browser/media/webrtc/media_stream_capture_indicator.h"
#include "chrome/browser/ui/tab_sharing/tab_sharing_infobar_delegate.h"
#include "components/infobars/content/content_infobar_manager.h"
#include "components/infobars/core/infobar.h"
#include "components/infobars/core/infobar_manager.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "content/public/browser/web_contents_user_data.h"
#include "ardia/core/ac_video_upscaling.h"
#import "ardia/core/ardiacore_internal.h"

namespace ardiacore {

namespace {

bool IsSharingNotice(infobars::InfoBar* infobar) {
  return infobar && infobar->delegate() &&
         infobar->delegate()->GetIdentifier() ==
             infobars::InfoBarDelegate::TAB_SHARING_INFOBAR_DELEGATE;
}

class SharingNoticeWatcher : public infobars::InfoBarManager::Observer,
                             public content::WebContentsUserData<SharingNoticeWatcher> {
 public:
  ~SharingNoticeWatcher() override = default;

  void OnInfoBarAdded(infobars::InfoBar* infobar) override {
    if (IsSharingNotice(infobar)) {
      Changed();
    }
  }
  void OnInfoBarRemoved(infobars::InfoBar* infobar, bool animate) override {
    if (IsSharingNotice(infobar)) {
      Changed();
    }
  }
  void OnInfoBarReplaced(infobars::InfoBar* old_infobar,
                         infobars::InfoBar* new_infobar) override {
    if (IsSharingNotice(old_infobar) || IsSharingNotice(new_infobar)) {
      Changed();
    }
  }
  void OnManagerWillBeDestroyed(infobars::InfoBarManager* manager) override {
    observation_.Reset();
  }

 private:
  friend class content::WebContentsUserData<SharingNoticeWatcher>;

  explicit SharingNoticeWatcher(content::WebContents* contents)
      : content::WebContentsUserData<SharingNoticeWatcher>(*contents) {
    if (auto* manager = infobars::ContentInfoBarManager::FromWebContents(contents)) {
      observation_.Observe(manager);
    }
  }

  void Changed() {
    content::WebContents& contents = GetWebContents();
    if (contents.IsBeingDestroyed()) {
      return;
    }
    if (TabBridge* bridge = TabBridge::FromWebContents(&contents)) {
      bridge->MediaAccessChanged();
    }
  }

  base::ScopedObservation<infobars::InfoBarManager, infobars::InfoBarManager::Observer>
      observation_{this};

  WEB_CONTENTS_USER_DATA_KEY_DECL();
};

WEB_CONTENTS_USER_DATA_KEY_IMPL(SharingNoticeWatcher);

class MediaCaptureObserver : public MediaStreamCaptureIndicator::Observer {
 public:
  explicit MediaCaptureObserver(scoped_refptr<MediaStreamCaptureIndicator> indicator)
      : indicator_(std::move(indicator)) {
    indicator_->AddObserver(this);
  }
  void OnIsCapturingVideoChanged(content::WebContents* contents, bool) override {
    Changed(contents);
  }
  void OnIsCapturingAudioChanged(content::WebContents* contents, bool) override {
    Changed(contents);
  }
  void OnIsCapturingTabChanged(content::WebContents* contents, bool) override {
    Changed(contents);
  }
  void OnIsCapturingWindowChanged(content::WebContents* contents, bool) override {
    Changed(contents);
  }
  void OnIsCapturingDisplayChanged(content::WebContents* contents, bool) override {
    Changed(contents);
  }

  NSDictionary* AccessOf(content::WebContents* contents) const {
    return @{
      @"camera" : @(indicator_->IsCapturingVideo(contents)),
      @"microphone" : @(indicator_->IsCapturingAudio(contents)),
      @"screen" : @(CapturingScreen(contents)),
    };
  }

  bool CapturingScreen(content::WebContents* contents) const {
    return indicator_->IsCapturingTab(contents) || indicator_->IsCapturingWindow(contents) ||
           indicator_->IsCapturingDisplay(contents);
  }

 private:
  void Changed(content::WebContents* contents) {
    if (contents) {
      if (CapturingScreen(contents)) {
        SharingNoticeWatcher::CreateForWebContents(contents);
      }
      TabBridge::GetOrCreate(contents)->MediaAccessChanged();
    }
    VideoUpscalingInputsChanged();
  }

  scoped_refptr<MediaStreamCaptureIndicator> indicator_;
};

MediaCaptureObserver*& CaptureObserver() {
  static MediaCaptureObserver* observer = nullptr;
  return observer;
}

}

void StartMediaCaptureObserver() {
  if (!CaptureObserver()) {
    CaptureObserver() = new MediaCaptureObserver(
        MediaCaptureDevicesDispatcher::GetInstance()->GetMediaStreamCaptureIndicator());
  }
}

bool IsCapturingScreen(content::WebContents* contents) {
  return CaptureObserver() && contents && CaptureObserver()->CapturingScreen(contents);
}

TabSharingInfoBarDelegate* TabSharingDelegateFor(content::WebContents* contents,
                                                 content::WebContents* capturer) {
  auto* manager =
      contents && capturer ? infobars::ContentInfoBarManager::FromWebContents(contents) : nullptr;
  if (!manager) {
    return nullptr;
  }
  TabSharingInfoBarDelegate* found = nullptr;
  for (infobars::InfoBar* infobar : manager->infobars()) {
    if (!IsSharingNotice(infobar)) {
      continue;
    }
    auto* sharing = static_cast<TabSharingInfoBarDelegate*>(infobar->delegate());
    content::RenderFrameHost* frame = content::RenderFrameHost::FromID(sharing->capturer_id());
    if (frame && content::WebContents::FromRenderFrameHost(frame) == capturer) {
      if (found) {
        return nullptr;
      }
      found = sharing;
    }
  }
  return found;
}

void TabBridge::MediaAccessChanged() {
  if (!CaptureObserver()) {
    return;
  }
  NSDictionary* access = CaptureObserver()->AccessOf(web_contents());
  TabSharingInfoBarDelegate* sharing =
      [access[@"screen"] boolValue] ? TabSharingDelegateFor(web_contents(), web_contents())
                                    : nullptr;
  content::WebContents* shared_tab = sharing ? sharing->shared_tab() : nullptr;
  if ([access isEqualToDictionary:media_access_] &&
      shared_tab == media_shared_tab_.get()) {
    return;
  }
  media_access_ = access;
  media_shared_tab_ = shared_tab ? shared_tab->GetWeakPtr() : nullptr;
  ArdiaCoreTab* tab = tab_;
  id<ArdiaCoreTabDelegate> delegate = tab.delegate;
  if ([delegate respondsToSelector:@selector(tab:didChangeMediaAccess:)]) {
    [delegate tab:tab didChangeMediaAccess:access];
  }
}

}
