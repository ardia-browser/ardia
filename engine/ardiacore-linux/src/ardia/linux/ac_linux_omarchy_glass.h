#ifndef ARDIA_LINUX_AC_LINUX_OMARCHY_GLASS_H_
#define ARDIA_LINUX_AC_LINUX_OMARCHY_GLASS_H_

#include "base/callback_list.h"
#include "base/functional/callback.h"

namespace ardia {

struct LinuxOmarchyGlassStatus {
  bool supported = false;
  bool active = false;
};

LinuxOmarchyGlassStatus LinuxOmarchyGlass();
base::CallbackListSubscription SubscribeLinuxOmarchyGlass(
    base::RepeatingCallback<void(const LinuxOmarchyGlassStatus&)> listener);

}

#endif
