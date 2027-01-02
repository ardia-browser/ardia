#include <cstdio>
#include <functional>
#include <memory>
#include <set>
#include <string>
#include <utility>

#define FROM_HERE 0

namespace base {

class FilePath {
 public:
  FilePath() = default;
  explicit FilePath(bool empty, bool absolute)
      : empty_(empty), absolute_(absolute) {}
  bool empty() const { return empty_; }
  bool IsAbsolute() const { return absolute_; }

 private:
  bool empty_ = true;
  bool absolute_ = false;
};

template <typename T>
class WeakPtr {
 public:
  explicit WeakPtr(T* ptr = nullptr) : ptr_(ptr) {}
  T* get() const { return ptr_; }

 private:
  T* ptr_;
};

template <typename F, typename... Args>
int BindOnce(F&&, Args&&...) {
  return 0;
}

}

template <typename T>
class scoped_refptr {
 public:
  explicit scoped_refptr(const T* ptr = nullptr) : ptr_(ptr) {}
  const T* get() const { return ptr_; }

 private:
  const T* ptr_;
};

namespace extensions {

class Extension {
 public:
  explicit Extension(std::string id, bool unpacked = false)
      : id_(std::move(id)), unpacked_(unpacked) {}
  const std::string& id() const { return id_; }
  int location() const { return unpacked_ ? 1 : 0; }
  const base::FilePath& path() const { return path_; }

 private:
  std::string id_;
  bool unpacked_;
  base::FilePath path_{false, true};
};

class ExtensionSet {
 public:
  bool Contains(const std::string& id) const { return ids.contains(id); }
  std::set<std::string> ids;
};

class Manifest {
 public:
  static bool IsUnpackedLocation(int location) { return location == 1; }
};

}

struct Profile {
  std::unique_ptr<extensions::Extension> owned_extension;
  extensions::ExtensionSet enabled;
  extensions::ExtensionSet disabled;
  extensions::ExtensionSet terminated;
  bool null_registrar = false;
  bool null_registry_after_reload = false;
  bool reload_fails = false;
  bool reload_destroys_extension = false;
  int reload_calls = 0;
  int file_task_calls = 0;
  std::string last_reload_id;

  base::WeakPtr<Profile> GetWeakPtr() { return base::WeakPtr<Profile>(this); }
};

namespace extensions {

class ExtensionRegistry {
 public:
  static ExtensionRegistry* Get(Profile* profile) {
    if (!profile || profile->null_registry_after_reload) {
      return nullptr;
    }
    static ExtensionRegistry registry;
    registry.profile_ = profile;
    return &registry;
  }
  const ExtensionSet& terminated_extensions() const {
    return profile_->terminated;
  }

 private:
  Profile* profile_ = nullptr;
};

class ExtensionRegistrar {
 public:
  static ExtensionRegistrar* Get(Profile* profile) {
    if (!profile || profile->null_registrar) {
      return nullptr;
    }
    static ExtensionRegistrar registrar;
    registrar.profile_ = profile;
    return &registrar;
  }
  void ReloadExtensionWithQuietFailure(const std::string& id) {
    ++profile_->reload_calls;
    profile_->last_reload_id = id;
    if (profile_->reload_destroys_extension) {
      profile_->owned_extension.reset();
    }
    if (!profile_->reload_fails) {
      if (profile_->terminated.ids.erase(id)) {
        profile_->enabled.ids.insert(id);
      }
    }
  }

 private:
  Profile* profile_ = nullptr;
};

class FileTaskRunner {
 public:
  explicit FileTaskRunner(Profile* profile = nullptr) : profile_(profile) {}
  void PostTaskAndReplyWithResult(int, int, int) {
    ++profile_->file_task_calls;
  }

 private:
  Profile* profile_;
};

inline Profile* g_active_profile = nullptr;

FileTaskRunner* GetExtensionFileTaskRunner() {
  static FileTaskRunner runner;
  runner = FileTaskRunner(g_active_profile);
  return &runner;
}

}

namespace ardia {

constexpr char kMovedFolder[] =
    "The extension no longer loads from the expected folder";

struct Outcome {
  int answers = 0;
  std::string error;
};

class Reply {
 public:
  explicit Reply(Outcome* outcome) : outcome_(outcome) {}
  void Ok() { ++outcome_->answers; }
  void Error(std::string message) {
    ++outcome_->answers;
    outcome_->error = std::move(message);
  }

 private:
  Outcome* outcome_;
};

int ReloadFlags(Profile*, const std::string&) { return 0; }
int ParseForReload(const base::FilePath&,
                   const base::FilePath&,
                   const std::string&,
                   int) {
  return 0;
}
void ReloadParsed(base::WeakPtr<Profile>,
                  scoped_refptr<const extensions::Extension>,
                  Reply,
                  int) {}

using extensions::Extension;
using extensions::ExtensionRegistry;

#include "reload_extension.inc"

}

namespace {

int failures = 0;

void Expect(bool ok, const char* scenario, const char* what) {
  if (!ok) {
    ++failures;
    std::printf("FAIL %s: %s\n", scenario, what);
  }
}

ardia::Outcome RunReload(Profile* profile,
                         const extensions::Extension* extension,
                         const base::FilePath& requested_path) {
  extensions::g_active_profile = profile;
  ardia::Outcome outcome;
  ardia::ReloadExtension(profile, extension, requested_path,
                         ardia::Reply(&outcome));
  return outcome;
}

void FailedPackedReloadReturnsErrorWithoutStalePointer() {
  const char* name = "failed packed reload stays terminated";
  Profile profile;
  profile.owned_extension =
      std::make_unique<extensions::Extension>("packed", false);
  profile.terminated.ids.insert("packed");
  profile.reload_fails = true;
  profile.reload_destroys_extension = true;
  const ardia::Outcome outcome =
      RunReload(&profile, profile.owned_extension.get(), base::FilePath());
  Expect(outcome.answers == 1, name, "answers once");
  Expect(outcome.error == "The extension didn't reload", name,
         "reports reload failure");
  Expect(profile.reload_calls == 1 && profile.last_reload_id == "packed", name,
         "calls registrar with id");
  Expect(profile.terminated.Contains("packed"), name, "remains terminated");
}

void SuccessfulPackedReloadReturnsOk() {
  const char* name = "successful packed reload";
  Profile profile;
  profile.owned_extension =
      std::make_unique<extensions::Extension>("packed", false);
  profile.terminated.ids.insert("packed");
  profile.reload_destroys_extension = true;
  const ardia::Outcome outcome =
      RunReload(&profile, profile.owned_extension.get(), base::FilePath());
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "returns ok");
  Expect(profile.reload_calls == 1 && profile.enabled.Contains("packed"), name,
         "moves extension to enabled");
}

void DisabledPackedReloadReturnsOk() {
  const char* name = "disabled packed reload";
  Profile profile;
  profile.owned_extension =
      std::make_unique<extensions::Extension>("packed", false);
  profile.disabled.ids.insert("packed");
  const ardia::Outcome outcome =
      RunReload(&profile, profile.owned_extension.get(), base::FilePath());
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "returns ok");
  Expect(profile.reload_calls == 1 && profile.disabled.Contains("packed"), name,
         "stays disabled without error");
}

void NullRegistryAfterReloadReturnsError() {
  const char* name = "null registry after packed reload";
  Profile profile;
  profile.owned_extension =
      std::make_unique<extensions::Extension>("packed", false);
  profile.terminated.ids.insert("packed");
  profile.null_registry_after_reload = true;
  const ardia::Outcome outcome =
      RunReload(&profile, profile.owned_extension.get(), base::FilePath());
  Expect(outcome.answers == 1, name, "answers once");
  Expect(outcome.error == "The extension didn't reload", name,
         "fails closed on null registry");
}

void NullProfileOrExtensionReturnsError() {
  const char* name = "null profile or extension";
  Profile profile;
  profile.owned_extension =
      std::make_unique<extensions::Extension>("packed", false);
  const ardia::Outcome null_profile =
      RunReload(nullptr, profile.owned_extension.get(), base::FilePath());
  Expect(null_profile.answers == 1 && null_profile.error == "No such extension",
         name, "null profile rejected");
  const ardia::Outcome null_extension =
      RunReload(&profile, nullptr, base::FilePath());
  Expect(null_extension.answers == 1 &&
             null_extension.error == "No such extension",
         name, "null extension rejected");
  Expect(profile.reload_calls == 0 && profile.file_task_calls == 0, name,
         "no reload started");
}

void NullRegistrarReturnsError() {
  const char* name = "null registrar";
  Profile profile;
  profile.owned_extension =
      std::make_unique<extensions::Extension>("packed", false);
  profile.null_registrar = true;
  const ardia::Outcome outcome =
      RunReload(&profile, profile.owned_extension.get(), base::FilePath());
  Expect(outcome.answers == 1 &&
             outcome.error == "The extension can't reload",
         name, "fails closed on null registrar");
  Expect(profile.reload_calls == 0, name, "does not call registrar");
}

void MovedFolderRefusedBeforeReload() {
  const char* name = "invalid requested path";
  Profile packed;
  packed.owned_extension =
      std::make_unique<extensions::Extension>("packed", false);
  const ardia::Outcome packed_outcome =
      RunReload(&packed, packed.owned_extension.get(),
                base::FilePath(false, true));
  Expect(packed_outcome.answers == 1 &&
             packed_outcome.error == ardia::kMovedFolder,
         name, "packed rejects requested path");
  Expect(packed.reload_calls == 0 && packed.file_task_calls == 0, name,
         "packed skips reload");

  Profile unpacked;
  unpacked.owned_extension =
      std::make_unique<extensions::Extension>("unpacked", true);
  const ardia::Outcome unpacked_outcome =
      RunReload(&unpacked, unpacked.owned_extension.get(),
                base::FilePath(false, false));
  Expect(unpacked_outcome.answers == 1 &&
             unpacked_outcome.error == ardia::kMovedFolder,
         name, "unpacked rejects relative path");
  Expect(unpacked.reload_calls == 0 && unpacked.file_task_calls == 0, name,
         "unpacked skips reload");
}

void ValidUnpackedPostsFileTask() {
  const char* name = "valid unpacked reload";
  Profile profile;
  profile.owned_extension =
      std::make_unique<extensions::Extension>("unpacked", true);
  const ardia::Outcome outcome =
      RunReload(&profile, profile.owned_extension.get(),
                base::FilePath(false, true));
  Expect(outcome.answers == 0 && profile.reload_calls == 0 &&
             profile.file_task_calls == 1,
         name, "posts async file task");
}

}

int main() {
  FailedPackedReloadReturnsErrorWithoutStalePointer();
  SuccessfulPackedReloadReturnsOk();
  DisabledPackedReloadReturnsOk();
  NullRegistryAfterReloadReturnsError();
  NullProfileOrExtensionReturnsError();
  NullRegistrarReturnsError();
  MovedFolderRefusedBeforeReload();
  ValidUnpackedPostsFileTask();
  if (failures) {
    return 1;
  }
  std::puts("extension reload scenarios passed");
  return 0;
}
