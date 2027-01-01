#include "chrome/browser/ardia/ac_auto_pip.h"

#include <utility>

#include "ardia/core/ac_content_hooks.h"
#include "base/time/time.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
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

}

void NotePictureInPictureRequest(content::WebContents* contents) {
  PictureInPictureRequest::GetOrCreateForCurrentDocument(
      contents->GetPrimaryMainFrame())->expires =
      base::TimeTicks::Now() + blink::kActivationLifespan;
}

bool BlockHiddenPictureInPicture(content::WebContents* contents) {
  auto* request = PictureInPictureRequest::GetForCurrentDocument(
      contents->GetPrimaryMainFrame());
  if (request && base::TimeTicks::Now() < std::exchange(request->expires, {})) {
    return false;
  }
  if (contents->GetVisibility() != content::Visibility::HIDDEN) {
    return false;
  }
  return g_ardia_auto_picture_in_picture_off ||
         AutoPipBlockedForSite(
             HostContentSettingsMapFactory::GetForProfile(contents->GetBrowserContext()),
             contents->GetLastCommittedURL());
}

}
