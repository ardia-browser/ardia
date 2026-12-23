#pragma once
#include "base/time/time.h"
#include "extensions/common/extension_id.h"
namespace extensions {
class ExtensionPrefs;
base::Time GetFirstInstallTime(const ExtensionPrefs* prefs, const ExtensionId& extension_id);
}
