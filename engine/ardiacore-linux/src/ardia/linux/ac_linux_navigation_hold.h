#ifndef ARDIA_LINUX_AC_LINUX_NAVIGATION_HOLD_H_
#define ARDIA_LINUX_AC_LINUX_NAVIGATION_HOLD_H_

#include <string>

#include "base/time/time.h"

class Profile;

namespace ardia {

void InstallLinuxNavigationHold();
void HoldLinuxNavigations(Profile* profile, base::TimeDelta deadline);
void ReleaseLinuxNavigations(Profile* profile, const std::string& why);

}

#endif
