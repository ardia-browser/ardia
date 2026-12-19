// Copyright 2026 Ardia. Ardia Source License 1.0 (see LICENSE.Ardia).

#ifndef CHROME_BROWSER_ARDIA_AC_CLI_VISIBLE_TABS_H_
#define CHROME_BROWSER_ARDIA_AC_CLI_VISIBLE_TABS_H_

#include "base/functional/callback_helpers.h"

namespace content {
class WebContents;
}

namespace ardia {

void InstallCliVisibleTabs();

base::ScopedClosureRunner KeepTabVisible(content::WebContents* contents);

}

#endif
