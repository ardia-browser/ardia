// Copyright 2026 Ardia. Apache-2.0.

#ifndef CHROME_BROWSER_ARDIA_AC_AUTO_PIP_H_
#define CHROME_BROWSER_ARDIA_AC_AUTO_PIP_H_

class GURL;
class HostContentSettingsMap;

namespace content {
class WebContents;
}

namespace ardia {

bool AutoPipBlockedForSite(HostContentSettingsMap* map, const GURL& site);
void NotePictureInPictureRequest(content::WebContents* contents);
bool ShouldBlockHiddenPictureInPicture(content::WebContents* contents);
bool BlockHiddenPictureInPicture(content::WebContents* contents);

}

#endif
