#ifndef ARDIA_DESKTOP_AC_DESKTOP_EXTENSION_REQUESTS_H_
#define ARDIA_DESKTOP_AC_DESKTOP_EXTENSION_REQUESTS_H_

#include <string>

#include "ardia/desktop/ac_desktop_engine_ops.h"
#include "chrome/browser/ui/extensions/extension_popup_types.h"

class Profile;

namespace ardia::desktop {

void InstallDesktopExtensionRequests(DesktopBridgeEventEmitter emit);
void UninstallDesktopExtensionRequests();
ShowPopupCallback TakePendingExtensionPopup(Profile* profile,
                                            const std::string& extension_id);

}

#endif
