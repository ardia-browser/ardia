#ifndef CHROME_BROWSER_ARDIA_AC_LAUNCH_FAVICON_H_
#define CHROME_BROWSER_ARDIA_AC_LAUNCH_FAVICON_H_

#include "content/public/browser/favicon_status.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_entry.h"
#include "content/public/browser/web_contents.h"
#include "third_party/blink/public/mojom/favicon/favicon_url.mojom.h"
#include "url/gurl.h"

namespace ardia {

inline GURL LaunchTabFavicon(content::WebContents* contents) {
  auto* entry = contents->GetController().GetLastCommittedEntry();
  if (entry && entry->GetFavicon().url.is_valid()) {
    return entry->GetFavicon().url;
  }
  for (const auto& candidate : contents->GetFaviconURLs()) {
    if (candidate && candidate->icon_url.is_valid()) {
      return candidate->icon_url;
    }
  }
  return GURL();
}

}

#endif
