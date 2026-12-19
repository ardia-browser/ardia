// Copyright 2026 Ardia. Ardia Source License 1.0 (see LICENSE.Ardia).

#ifndef CHROME_BROWSER_ARDIA_AC_TAB_RESTORE_H_
#define CHROME_BROWSER_ARDIA_AC_TAB_RESTORE_H_

namespace content {
class WebContents;
}

namespace ardia {

void StartTabHistoryCleaner();
bool CanKeepTabHistory(content::WebContents* contents);
bool KeepTabHistory(content::WebContents* contents);
bool KeepTabHistoryWhenClosed(content::WebContents* contents);

}

#endif
