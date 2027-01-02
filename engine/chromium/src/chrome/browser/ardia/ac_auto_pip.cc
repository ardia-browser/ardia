// Copyright 2026 Ardia. Apache-2.0.

#include "chrome/browser/ardia/ac_auto_pip.h"

#include <utility>

#include "ardia/core/ac_content_hooks.h"
#include "base/time/time.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/content_settings/core/common/content_settings_types.h"
#include "content/public/browser/document_user_data.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "third_party/blink/public/common/frame/user_activation_state.h"

namespace ardia {
namespace {

class PictureInPictureRequest
    : public content::DocumentUserData<PictureInPictureRequest> {
 public:
  explicit PictureInPictureRequest(content::RenderFrameHost* frame)
      : content::DocumentUserData<PictureInPictureRequest>(frame) {}
  ~PictureInPictureRequest() override = default;

  base::TimeTicks expires;
  DOCUMENT_USER_DATA_KEY_DECL();
};

DOCUMENT_USER_DATA_KEY_IMPL(PictureInPictureRequest);

bool HiddenPictureInPictureBlocked(content::WebContents* contents,
                                   bool consume) {
  if (!contents) {
    return false;
  }
  if (content::RenderFrameHost* frame = contents->GetPrimaryMainFrame()) {
    auto* request = PictureInPictureRequest::GetForCurrentDocument(frame);
    if (request) {
      const base::TimeTicks expires =
          consume ? std::exchange(request->expires, {}) : request->expires;
      if (base::TimeTicks::Now() < expires) {
        return false;
      }
    }
  }
  if (contents->GetVisibility() == content::Visibility::VISIBLE) {
    return false;
  }
  if (g_ardia_auto_picture_in_picture_off) {
    return true;
  }
  auto* context = contents->GetBrowserContext();
  auto* map =
      context ? HostContentSettingsMapFactory::GetForProfile(context) : nullptr;
  if (!map) {
    return false;
  }
  const GURL& url = contents->GetLastCommittedURL();
  return map->GetContentSetting(
             url, url, ContentSettingsType::AUTO_PICTURE_IN_PICTURE) ==
             CONTENT_SETTING_BLOCK ||
         AutoPipBlockedForSite(map, url);
}

}

void NotePictureInPictureRequest(content::WebContents* contents) {
  if (!contents) {
    return;
  }
  if (content::RenderFrameHost* frame = contents->GetPrimaryMainFrame()) {
    PictureInPictureRequest::GetOrCreateForCurrentDocument(frame)->expires =
        base::TimeTicks::Now() + blink::kActivationLifespan;
  }
}

bool ShouldBlockHiddenPictureInPicture(content::WebContents* contents) {
  return HiddenPictureInPictureBlocked(contents, false);
}

bool BlockHiddenPictureInPicture(content::WebContents* contents) {
  return HiddenPictureInPictureBlocked(contents, true);
}

}
