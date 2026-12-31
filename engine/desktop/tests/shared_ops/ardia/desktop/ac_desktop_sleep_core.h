#pragma once
#include <vector>
#include "base/values.h"
namespace content { class WebContents; }
namespace ardia::desktop {
inline base::ListValue SleepDesktopTabIfHidden(content::WebContents*, double, std::vector<int>) { return {}; }
inline base::ListValue SleepDesktopTabIfUnused(content::WebContents*, double, std::vector<int>) { return {}; }
}
