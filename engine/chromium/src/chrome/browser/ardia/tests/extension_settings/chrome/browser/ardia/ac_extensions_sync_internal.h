#pragma once
#include <string>
#include "extensions/browser/management_policy.h"
#include "extensions/common/extension.h"
class Profile;
namespace content {
class BrowserContext;
}
namespace ardia {
namespace extensions_sync_internal {
bool Syncable(content::BrowserContext* context, const extensions::Extension* extension);
const extensions::Extension* Installed(Profile* profile, const std::string& id);
extensions::ManagementPolicy* Policy(Profile* profile);
}
}
