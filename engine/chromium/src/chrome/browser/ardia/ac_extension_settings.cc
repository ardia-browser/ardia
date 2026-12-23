// Copyright 2026 Ardia. Apache-2.0.

#include <cstddef>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/memory/ref_counted.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/strings/string_number_conversions.h"
#include "base/time/time.h"
#include "base/values.h"
#include "chrome/browser/ardia/ac_engine.h"
#include "chrome/browser/ardia/ac_extensions_sync_internal.h"
#include "chrome/browser/profiles/profile.h"
#include "components/crx_file/id_util.h"
#include "extensions/browser/api/storage/settings_namespace.h"
#include "extensions/browser/api/storage/storage_area_namespace.h"
#include "extensions/browser/api/storage/storage_frontend.h"
#include "extensions/browser/extension_prefs.h"
#include "extensions/browser/install_prefs_helper.h"
#include "extensions/browser/management_policy.h"
#include "extensions/common/api/storage.h"
#include "extensions/common/extension.h"
#include "extensions/common/mojom/api_permission_id.mojom-shared.h"
#include "extensions/common/permissions/permissions_data.h"

namespace ardia {
namespace {

constexpr size_t kMaxSettingsArgsBytes = 8 * 1024 * 1024;

using extensions::Extension;
using extensions::StorageAreaNamespace;
using extensions::StorageFrontend;

bool HasStoragePermission(const Extension& extension) {
  const extensions::PermissionsData* permissions = extension.permissions_data();
  return permissions &&
         permissions->HasAPIPermission(
             extensions::mojom::APIPermissionID::kStorage);
}

bool Allowed(Profile* profile, const Extension& extension) {
  return extensions_sync_internal::Syncable(profile, &extension) &&
         extensions_sync_internal::Policy(profile)->UserMayModifySettings(
             &extension, nullptr) &&
         HasStoragePermission(extension);
}

StorageFrontend* SyncStorage(Profile* profile) {
  StorageFrontend* frontend = StorageFrontend::Get(profile);
  if (!frontend ||
      !frontend->IsStorageEnabled(extensions::settings_namespace::SYNC)) {
    return nullptr;
  }
  return frontend;
}

void OnRead(Reply reply,
            std::optional<std::string> installed,
            StorageFrontend::GetResult result) {
  if (!result.status.success || !result.data) {
    reply.Send(base::DictValue().Set("state", "failed"));
    return;
  }
  base::DictValue out;
  out.Set("state", "ok");
  out.Set("values", std::move(*result.data));
  if (installed) {
    out.Set("installed", *installed);
  }
  reply.Send(std::move(out));
}

class SettingsWrite : public base::RefCounted<SettingsWrite> {
 public:
  SettingsWrite(scoped_refptr<const Extension> extension,
                base::WeakPtr<Profile> profile,
                Reply reply)
      : extension_(std::move(extension)),
        profile_(profile),
        reply_(std::move(reply)) {}

  void Start(std::vector<std::string> remove, base::DictValue set) {
    set_ = std::move(set);
    if (remove.empty()) {
      return SetNow();
    }
    StorageFrontend* frontend = Frontend();
    if (!frontend) {
      return Fail();
    }
    frontend->Remove(
        extension_, StorageAreaNamespace::kSync, remove,
        base::BindOnce(&SettingsWrite::Removed, base::WrapRefCounted(this)));
  }

 private:
  friend class base::RefCounted<SettingsWrite>;
  ~SettingsWrite() = default;

  static void Removed(scoped_refptr<SettingsWrite> write,
                      StorageFrontend::ResultStatus status) {
    if (!status.success) {
      return write->Fail();
    }
    write->SetNow();
  }

  static void SetDone(scoped_refptr<SettingsWrite> write,
                      StorageFrontend::ResultStatus status) {
    if (!status.success) {
      return write->Fail();
    }
    write->Done();
  }

  StorageFrontend* Frontend() {
    Profile* profile = profile_.get();
    return profile ? SyncStorage(profile) : nullptr;
  }

  void SetNow() {
    if (set_.size() == 0) {
      return Done();
    }
    StorageFrontend* frontend = Frontend();
    if (!frontend) {
      return Fail();
    }
    frontend->Set(
        extension_, StorageAreaNamespace::kSync, std::move(set_),
        base::BindOnce(&SettingsWrite::SetDone, base::WrapRefCounted(this)));
  }

  void Done() { reply_.Send(base::DictValue().Set("state", "ok")); }
  void Fail() { reply_.Send(base::DictValue().Set("state", "failed")); }

  scoped_refptr<const Extension> extension_;
  base::WeakPtr<Profile> profile_;
  Reply reply_;
  base::DictValue set_;
};

}
}

AC_PROFILE_CALL(ac_extension_settings_read,
                ardia::Sensitive{ardia::kMaxSettingsArgsBytes}) {
  const std::string id = call.String("id");
  if (!crx_file::id_util::IdIsValid(id)) {
    return call.TakeReply().Error("not an extension id");
  }
  Profile* profile = call.profile();
  const extensions::Extension* installed =
      ardia::extensions_sync_internal::Installed(profile, id);
  if (!installed) {
    return call.TakeReply().Send(base::DictValue().Set("state", "absent"));
  }
  scoped_refptr<const extensions::Extension> extension =
      base::WrapRefCounted(installed);
  if (!ardia::Allowed(profile, *extension.get())) {
    return call.TakeReply().Send(base::DictValue().Set("state", "kept"));
  }
  extensions::StorageFrontend* frontend = ardia::SyncStorage(profile);
  if (!frontend) {
    return call.TakeReply().Send(base::DictValue().Set("state", "failed"));
  }
  const base::Time first_install = extensions::GetFirstInstallTime(
      extensions::ExtensionPrefs::Get(profile), id);
  std::optional<std::string> installed_at;
  if (!first_install.is_null()) {
    installed_at = base::NumberToString(
        first_install.InMillisecondsSinceUnixEpoch());
  }
  frontend->GetValues(
      extension, extensions::StorageAreaNamespace::kSync, std::nullopt,
      base::BindOnce(&ardia::OnRead, call.TakeReply(),
                     std::move(installed_at)));
}

AC_PROFILE_CALL(ac_extension_settings_write,
                ardia::Sensitive{ardia::kMaxSettingsArgsBytes}) {
  const std::string id = call.String("id");
  if (!crx_file::id_util::IdIsValid(id)) {
    return call.TakeReply().Error("not an extension id");
  }
  Profile* profile = call.profile();
  const extensions::Extension* installed =
      ardia::extensions_sync_internal::Installed(profile, id);
  if (!installed) {
    return call.TakeReply().Send(base::DictValue().Set("state", "absent"));
  }
  scoped_refptr<const extensions::Extension> extension =
      base::WrapRefCounted(installed);
  if (!ardia::Allowed(profile, *extension.get())) {
    return call.TakeReply().Send(base::DictValue().Set("state", "kept"));
  }
  const base::Value* raw_set = call.args().Find("set");
  const base::Value* raw_remove = call.args().Find("remove");
  if (raw_set && !raw_set->is_dict()) {
    return call.TakeReply().Error("set must be an object");
  }
  if (raw_remove && !raw_remove->is_list()) {
    return call.TakeReply().Error("remove must be a list of strings");
  }
  const base::DictValue* set = raw_set ? raw_set->GetIfDict() : nullptr;
  const base::ListValue* remove =
      raw_remove ? raw_remove->GetIfList() : nullptr;
  if ((set ? set->size() : 0) + (remove ? remove->size() : 0) >
      static_cast<size_t>(extensions::api::storage::sync::MAX_ITEMS)) {
    return call.TakeReply().Error("too many settings in one call");
  }
  std::vector<std::string> keys;
  if (remove) {
    keys.reserve(remove->size());
    for (const base::Value& key : *remove) {
      const std::string* text = key.GetIfString();
      if (!text) {
        return call.TakeReply().Error("remove must be a list of strings");
      }
      keys.push_back(*text);
    }
  }
  extensions::StorageFrontend* frontend = ardia::SyncStorage(profile);
  if (!frontend) {
    return call.TakeReply().Send(base::DictValue().Set("state", "failed"));
  }
  base::DictValue values;
  if (set) {
    values = set->Clone();
  }
  base::MakeRefCounted<ardia::SettingsWrite>(extension, profile->GetWeakPtr(),
                                             call.TakeReply())
      ->Start(std::move(keys), std::move(values));
}
