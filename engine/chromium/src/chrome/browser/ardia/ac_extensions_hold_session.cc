// Copyright 2026 Ardia. Apache-2.0.

#include "base/values.h"
#include "chrome/browser/ardia/ac_engine.h"
#include "chrome/browser/profiles/profile.h"
#include "extensions/browser/api/storage/session_storage_manager.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/common/extension.h"
#include "extensions/common/manifest.h"
#include "extensions/common/mojom/api_permission_id.mojom-shared.h"
#include "extensions/common/permissions/permission_set.h"
#include "extensions/common/permissions/permissions_parser.h"

namespace ardia {
namespace {

bool DeclaresPrivacy(const extensions::Extension& extension) {
  constexpr extensions::mojom::APIPermissionID kPrivacy =
      extensions::mojom::APIPermissionID::kPrivacy;
  return extensions::PermissionsParser::GetRequiredPermissions(&extension)
                 .apis()
                 .count(kPrivacy) ||
         extensions::PermissionsParser::GetOptionalPermissions(&extension)
                 .apis()
                 .count(kPrivacy);
}

bool CountsForSessionHold(const extensions::Extension& extension) {
  return !extensions::Manifest::IsComponentLocation(extension.location()) &&
         DeclaresPrivacy(extension);
}

}
}

AC_PROFILE_CALL(ac_extensions_hold_session) {
  extensions::ExtensionRegistry* registry =
      extensions::ExtensionRegistry::Get(call.profile());
  extensions::SessionStorageManager* storage =
      extensions::SessionStorageManager::GetForBrowserContext(call.profile());
  if (!registry || !storage) {
    return call.TakeReply().Error("extension session storage could not be read");
  }
  bool holds = false;
  for (const auto& extension : registry->enabled_extensions()) {
    if (ardia::CountsForSessionHold(*extension) &&
        !storage->GetKeys(extension->id()).empty()) {
      holds = true;
      break;
    }
  }
  call.TakeReply().Send(base::DictValue().Set("holds", base::Value(holds)));
}
