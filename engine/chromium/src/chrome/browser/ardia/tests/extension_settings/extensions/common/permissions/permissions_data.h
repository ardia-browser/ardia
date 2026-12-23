#pragma once
#include "extensions/common/mojom/api_permission_id.mojom-shared.h"
namespace extensions {
class PermissionsData {
 public:
  bool HasAPIPermission(mojom::APIPermissionID permission) const {
    return storage && permission == mojom::APIPermissionID::kStorage;
  }
  bool storage = true;
};
}
