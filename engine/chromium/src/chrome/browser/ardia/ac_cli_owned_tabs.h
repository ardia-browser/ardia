// Copyright 2026 Ardia. Ardia Source License 1.0 (see LICENSE.Ardia).

#ifndef CHROME_BROWSER_ARDIA_AC_CLI_OWNED_TABS_H_
#define CHROME_BROWSER_ARDIA_AC_CLI_OWNED_TABS_H_

#include <string>

namespace content {
class WebContents;
}

namespace ardia {

void NoteCliOwnedTarget(const std::string& target_id);
void ForgetCliOwnedTarget(const std::string& target_id);
bool IsCliOwnedTab(content::WebContents* contents);

}

#endif
