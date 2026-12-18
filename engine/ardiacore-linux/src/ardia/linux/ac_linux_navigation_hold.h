#ifndef ARDIA_LINUX_AC_LINUX_NAVIGATION_HOLD_H_
#define ARDIA_LINUX_AC_LINUX_NAVIGATION_HOLD_H_

#include <string>
#include <string_view>

#include "base/values.h"

class Profile;

namespace ardia {

void InstallLinuxNavigationHold();
void HoldLinuxNavigations(Profile* profile);
void ReleaseLinuxNavigations(Profile* profile, const std::string& why);
bool RunNavigationHoldOp(Profile* profile, std::string_view op, const base::DictValue& args);

}

#endif
