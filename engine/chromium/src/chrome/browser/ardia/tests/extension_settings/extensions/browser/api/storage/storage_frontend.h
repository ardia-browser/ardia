#pragma once
#include <optional>
#include <string>
#include <vector>
#include "base/functional/callback.h"
#include "base/memory/scoped_refptr.h"
#include "base/values.h"
#include "extensions/browser/api/storage/settings_namespace.h"
#include "extensions/browser/api/storage/storage_area_namespace.h"
namespace content {
class BrowserContext;
}
namespace extensions {
class Extension;
class StorageFrontend {
 public:
  struct ResultStatus {
    bool success = true;
    std::optional<std::string> error;
  };
  struct GetResult {
    ResultStatus status;
    std::optional<base::DictValue> data;
  };
  static StorageFrontend* Get(content::BrowserContext* context);
  bool IsStorageEnabled(settings_namespace::Namespace settings_namespace) const;
  void GetValues(scoped_refptr<const Extension> extension,
                 StorageAreaNamespace storage_area,
                 std::optional<std::vector<std::string>> keys,
                 base::OnceCallback<void(GetResult)> callback);
  void Set(scoped_refptr<const Extension> extension,
           StorageAreaNamespace storage_area,
           base::DictValue values,
           base::OnceCallback<void(ResultStatus)> callback);
  void Remove(scoped_refptr<const Extension> extension,
              StorageAreaNamespace storage_area,
              const std::vector<std::string>& keys,
              base::OnceCallback<void(ResultStatus)> callback);
};
}
