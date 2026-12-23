#include <cstdio>
#include <map>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "chrome/browser/ardia/ac_engine.h"
#include "chrome/browser/ardia/ac_extensions_sync_internal.h"
#include "chrome/browser/profiles/profile.h"
#include "components/crx_file/id_util.h"
#include "extensions/browser/api/storage/storage_frontend.h"
#include "extensions/browser/extension_prefs.h"
#include "extensions/browser/install_prefs_helper.h"
#include "extensions/browser/management_policy.h"
#include "extensions/common/extension.h"

void ac_extension_settings_read(ardia::Call& call);
void ac_extension_settings_write(ardia::Call& call);

namespace {

const std::string kId = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const std::string kBadId = "not-an-extension-id";

int failures = 0;

void Expect(bool ok, const std::string& scenario, const std::string& what) {
  if (!ok) {
    ++failures;
    std::printf("FAIL %s: %s\n", scenario.c_str(), what.c_str());
  }
}

struct FakeStorage {
  bool present = true;
  bool enabled = true;
  bool get_fails = false;
  bool remove_fails = false;
  bool set_fails = false;
  bool drop_profile_on_remove = false;
  int64_t first_install_ms = 1700000000000;
  Profile* profile = nullptr;
  base::DictValue stored;
  std::vector<std::string> ops;
  std::vector<std::string> removed;
  base::DictValue last_set;
};

FakeStorage storage;
std::map<std::string, scoped_refptr<extensions::Extension>> registry;
bool syncable = true;
bool policy_allows = true;

class FakeFrontend : public extensions::StorageFrontend {};

FakeFrontend frontend;

}

namespace crx_file {
namespace id_util {
bool IdIsValid(std::string_view id) {
  if (id.size() != 32) return false;
  for (char c : id) {
    if (c < 'a' || c > 'p') return false;
  }
  return true;
}
}
}

namespace extensions {
bool ManagementPolicy::UserMayModifySettings(const Extension*, std::u16string*) const {
  return policy_allows;
}

ExtensionPrefs* ExtensionPrefs::Get(content::BrowserContext*) {
  static ExtensionPrefs prefs;
  return &prefs;
}

base::Time GetFirstInstallTime(const ExtensionPrefs*, const ExtensionId&) {
  return base::Time(storage.first_install_ms);
}

StorageFrontend* StorageFrontend::Get(content::BrowserContext*) {
  return storage.present ? &frontend : nullptr;
}

bool StorageFrontend::IsStorageEnabled(settings_namespace::Namespace ns) const {
  return storage.enabled && ns == settings_namespace::SYNC;
}

void StorageFrontend::GetValues(scoped_refptr<const Extension>,
                                StorageAreaNamespace,
                                std::optional<std::vector<std::string>>,
                                base::OnceCallback<void(GetResult)> callback) {
  GetResult result;
  if (storage.get_fails) {
    result.status.success = false;
    result.status.error = "secret key name";
  } else {
    result.data = storage.stored.Clone();
  }
  std::move(callback).Run(std::move(result));
}

void StorageFrontend::Set(scoped_refptr<const Extension>,
                          StorageAreaNamespace,
                          base::DictValue values,
                          base::OnceCallback<void(ResultStatus)> callback) {
  storage.ops.push_back("set");
  storage.last_set = values.Clone();
  ResultStatus status;
  if (storage.set_fails) {
    status.success = false;
    status.error = "secret key name";
  }
  std::move(callback).Run(status);
}

void StorageFrontend::Remove(scoped_refptr<const Extension>,
                             StorageAreaNamespace,
                             const std::vector<std::string>& keys,
                             base::OnceCallback<void(ResultStatus)> callback) {
  storage.ops.push_back("remove");
  storage.removed = keys;
  if (storage.drop_profile_on_remove && storage.profile) {
    storage.profile->weak_factory.InvalidateWeakPtrs();
  }
  ResultStatus status;
  if (storage.remove_fails) {
    status.success = false;
    status.error = "secret key name";
  }
  std::move(callback).Run(status);
}
}

namespace ardia {
namespace extensions_sync_internal {
bool Syncable(content::BrowserContext*, const extensions::Extension* extension) {
  return extension && syncable;
}
const extensions::Extension* Installed(Profile*, const std::string& id) {
  auto found = registry.find(id);
  return found == registry.end() ? nullptr : found->second.get();
}
extensions::ManagementPolicy* Policy(Profile*) {
  static extensions::ManagementPolicy policy;
  return &policy;
}
}
}

namespace {

void Reset(Profile& profile) {
  storage = FakeStorage();
  storage.profile = &profile;
  registry.clear();
  syncable = true;
  policy_allows = true;
}

scoped_refptr<extensions::Extension> AddExtension(const std::string& id) {
  auto extension = base::MakeRefCounted<extensions::Extension>(id);
  registry[id] = extension;
  return extension;
}

void Read(Profile& profile, const std::string& id, ardia::Outcome* outcome) {
  ardia::Call call(&profile, base::DictValue().Set("id", id), outcome);
  ac_extension_settings_read(call);
}

void Write(Profile& profile,
           const std::string& id,
           base::DictValue set,
           base::ListValue remove,
           ardia::Outcome* outcome) {
  ardia::Call call(&profile,
                   base::DictValue().Set("id", id).Set("set", std::move(set)).Set("remove", std::move(remove)),
                   outcome);
  ac_extension_settings_write(call);
}

std::string StateOf(const ardia::Outcome& outcome) {
  const std::string* state = outcome.result.FindString("state");
  return state ? *state : std::string();
}

void BadIdIsAnError() {
  const std::string scenario = "bad id";
  Profile profile;
  Reset(profile);
  ardia::Outcome read;
  Read(profile, kBadId, &read);
  Expect(read.replies == 1 && !read.ok && read.error == "not an extension id", scenario, "read refuses a bad id");
  ardia::Outcome write;
  Write(profile, kBadId, base::DictValue(), base::ListValue(), &write);
  Expect(write.replies == 1 && !write.ok && write.error == "not an extension id", scenario, "write refuses a bad id");
}

void AbsentExtensionIsAbsent() {
  const std::string scenario = "absent";
  Profile profile;
  Reset(profile);
  ardia::Outcome read;
  Read(profile, kId, &read);
  Expect(read.ok && StateOf(read) == "absent" && !read.result.Find("values"), scenario, "read says absent");
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("k", "v"), base::ListValue(), &write);
  Expect(write.ok && StateOf(write) == "absent", scenario, "write says absent");
  Expect(storage.ops.empty(), scenario, "absent writes touch nothing");
}

void UnsyncableExtensionIsKept() {
  const std::string scenario = "unsyncable";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  syncable = false;
  ardia::Outcome read;
  Read(profile, kId, &read);
  Expect(read.ok && StateOf(read) == "kept", scenario, "read keeps an unsyncable extension");
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("k", "v"), base::ListValue(), &write);
  Expect(write.ok && StateOf(write) == "kept", scenario, "write keeps an unsyncable extension");
  Expect(storage.ops.empty(), scenario, "unsyncable writes touch nothing");
}

void PolicyManagedExtensionIsKept() {
  const std::string scenario = "policy";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  policy_allows = false;
  ardia::Outcome read;
  Read(profile, kId, &read);
  Expect(read.ok && StateOf(read) == "kept", scenario, "read keeps a policy-managed extension");
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("k", "v"), base::ListValue(), &write);
  Expect(write.ok && StateOf(write) == "kept", scenario, "write keeps a policy-managed extension");
}

void NoStoragePermissionIsKept() {
  const std::string scenario = "no storage permission";
  Profile profile;
  Reset(profile);
  auto extension = AddExtension(kId);
  extension->mutable_permissions_data()->storage = false;
  ardia::Outcome read;
  Read(profile, kId, &read);
  Expect(read.ok && StateOf(read) == "kept", scenario, "read keeps an extension without storage permission");
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("k", "v"), base::ListValue(), &write);
  Expect(write.ok && StateOf(write) == "kept", scenario, "write keeps an extension without storage permission");
}

void ReadReturnsValues() {
  const std::string scenario = "read ok";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  storage.stored.Set("theme", "dark");
  ardia::Outcome read;
  Read(profile, kId, &read);
  Expect(read.ok && StateOf(read) == "ok", scenario, "read succeeds");
  const base::DictValue* values = read.result.FindDict("values");
  Expect(values && values->FindString("theme") && *values->FindString("theme") == "dark", scenario, "read returns values");
  const std::string* installed = read.result.FindString("installed");
  Expect(installed && *installed == "1700000000000", scenario, "read carries the first install time");
}

void UnknownInstallTimeLeavesItOut() {
  const std::string scenario = "unknown install time";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  storage.first_install_ms = 0;
  ardia::Outcome read;
  Read(profile, kId, &read);
  Expect(read.ok && StateOf(read) == "ok", scenario, "read succeeds");
  Expect(!read.result.Find("installed"), scenario, "unknown install time leaves installed out");
}

void ReadFailureHasNoValues() {
  const std::string scenario = "read failure";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  storage.get_fails = true;
  ardia::Outcome read;
  Read(profile, kId, &read);
  Expect(read.ok && StateOf(read) == "failed", scenario, "read failure says failed");
  Expect(!read.result.Find("values"), scenario, "read failure carries no values");
  Expect(!read.result.Find("installed"), scenario, "read failure carries no installed time");
}

void DisabledExtensionWorks() {
  const std::string scenario = "disabled";
  Profile profile;
  Reset(profile);
  auto extension = AddExtension(kId);
  extension->enabled = false;
  storage.stored.Set("k", "v");
  ardia::Outcome read;
  Read(profile, kId, &read);
  Expect(read.ok && StateOf(read) == "ok", scenario, "disabled extension reads");
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("k", "v"), base::ListValue(), &write);
  Expect(write.ok && StateOf(write) == "ok", scenario, "disabled extension writes");
}

void WriteRemovesThenSets() {
  const std::string scenario = "write order";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("a", "1").Set("b", "2"),
        base::ListValue().Append(std::string("old")), &write);
  Expect(write.ok && StateOf(write) == "ok", scenario, "write succeeds");
  Expect(storage.ops == std::vector<std::string>({"remove", "set"}), scenario, "remove runs before set");
  Expect(storage.removed == std::vector<std::string>({"old"}), scenario, "remove gets the keys");
  Expect(storage.last_set.FindString("a") && *storage.last_set.FindString("a") == "1", scenario, "set gets the values");
}

void WriteRemoveOnlyAndSetOnly() {
  const std::string scenario = "write parts";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  ardia::Outcome remove_only;
  Write(profile, kId, base::DictValue(), base::ListValue().Append(std::string("old")), &remove_only);
  Expect(remove_only.ok && StateOf(remove_only) == "ok", scenario, "remove-only succeeds");
  Expect(storage.ops == std::vector<std::string>({"remove"}), scenario, "remove-only removes");
  storage.ops.clear();
  ardia::Outcome set_only;
  Write(profile, kId, base::DictValue().Set("a", "1"), base::ListValue(), &set_only);
  Expect(set_only.ok && StateOf(set_only) == "ok", scenario, "set-only succeeds");
  Expect(storage.ops == std::vector<std::string>({"set"}), scenario, "set-only sets");
  storage.ops.clear();
  ardia::Outcome empty;
  Write(profile, kId, base::DictValue(), base::ListValue(), &empty);
  Expect(empty.ok && StateOf(empty) == "ok", scenario, "empty write succeeds");
  Expect(storage.ops.empty(), scenario, "empty write touches nothing");
}

void TooManySettingsRefused() {
  const std::string scenario = "too many";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  base::DictValue set;
  for (int i = 0; i < 512; ++i) set.Set("k" + std::to_string(i), i);
  ardia::Outcome over;
  Write(profile, kId, set.Clone(), base::ListValue().Append(std::string("old")), &over);
  Expect(over.replies == 1 && !over.ok && over.error == "too many settings in one call", scenario, "513 entries refused");
  Expect(storage.ops.empty(), scenario, "refused write touches nothing");
  ardia::Outcome exact;
  Write(profile, kId, std::move(set), base::ListValue(), &exact);
  Expect(exact.ok && StateOf(exact) == "ok", scenario, "512 entries accepted");
}

void NonStringRemoveRefused() {
  const std::string scenario = "non-string remove";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  ardia::Outcome bad;
  Write(profile, kId, base::DictValue(), base::ListValue().Append(7), &bad);
  Expect(bad.replies == 1 && !bad.ok && bad.error == "remove must be a list of strings", scenario, "non-string refused");
  Expect(storage.ops.empty(), scenario, "refused write touches nothing");
}

void FailedSetReportsFailed() {
  const std::string scenario = "failed set";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  storage.set_fails = true;
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("k", "v"), base::ListValue(), &write);
  Expect(write.ok && StateOf(write) == "failed", scenario, "failed set says failed");
}

void FailedRemoveSkipsSet() {
  const std::string scenario = "failed remove";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  storage.remove_fails = true;
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("k", "v"), base::ListValue().Append(std::string("old")), &write);
  Expect(write.ok && StateOf(write) == "failed", scenario, "failed remove says failed");
  Expect(storage.ops == std::vector<std::string>({"remove"}), scenario, "failed remove skips set");
}

void DisabledStorageDoesNotCrash() {
  const std::string scenario = "storage disabled";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  storage.enabled = false;
  ardia::Outcome read;
  Read(profile, kId, &read);
  Expect(read.replies == 1 && read.ok && StateOf(read) == "failed", scenario, "read says failed");
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("k", "v"), base::ListValue(), &write);
  Expect(write.replies == 1 && write.ok && StateOf(write) == "failed", scenario, "write says failed");
  Expect(storage.ops.empty(), scenario, "disabled storage touches nothing");
  storage.present = false;
  ardia::Outcome missing;
  Read(profile, kId, &missing);
  Expect(missing.replies == 1 && missing.ok && StateOf(missing) == "failed", scenario, "missing frontend says failed");
}

void ProfileGoneBetweenRemoveAndSet() {
  const std::string scenario = "profile gone";
  Profile profile;
  Reset(profile);
  AddExtension(kId);
  storage.drop_profile_on_remove = true;
  ardia::Outcome write;
  Write(profile, kId, base::DictValue().Set("k", "v"), base::ListValue().Append(std::string("old")), &write);
  Expect(write.replies == 1 && write.ok && StateOf(write) == "failed", scenario, "write says failed");
  Expect(storage.ops == std::vector<std::string>({"remove"}), scenario, "set is not called after the profile is gone");
}

}

int main() {
  BadIdIsAnError();
  AbsentExtensionIsAbsent();
  UnsyncableExtensionIsKept();
  PolicyManagedExtensionIsKept();
  NoStoragePermissionIsKept();
  ReadReturnsValues();
  UnknownInstallTimeLeavesItOut();
  ReadFailureHasNoValues();
  DisabledExtensionWorks();
  WriteRemovesThenSets();
  WriteRemoveOnlyAndSetOnly();
  TooManySettingsRefused();
  NonStringRemoveRefused();
  FailedSetReportsFailed();
  FailedRemoveSkipsSet();
  DisabledStorageDoesNotCrash();
  ProfileGoneBetweenRemoveAndSet();
  if (failures) {
    std::printf("%d failures\n", failures);
    return 1;
  }
  std::puts("extension settings scenarios passed");
  return 0;
}
