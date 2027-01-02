#pragma once
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/visibility.h"
#include "url/gurl.h"

class Profile;
namespace content {
class WebContents {
 public:
  Profile* GetBrowserContext() { return profile; }
  const GURL& GetLastCommittedURL() const { return url; }
  RenderFrameHost* GetPrimaryMainFrame() { return frame; }
  Visibility GetVisibility() const { return visibility; }

  Profile* profile;
  GURL url;
  RenderFrameHost* frame;
  Visibility visibility;
};
}
