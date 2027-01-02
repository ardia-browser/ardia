#include <cstddef>
#include <cstdio>
#include <set>
#include <string>
#include <utility>

namespace base {
class FilePath {
 public:
  bool empty() const { return true; }
};
}

namespace extensions {

class Extension {
 public:
  explicit Extension(std::string id) : id_(std::move(id)) {}
  const std::string& id() const { return id_; }

 private:
  std::string id_;
};

namespace disable_reason {
enum DisableReason { DISABLE_USER_ACTION };
}

class ExtensionSet {
 public:
  bool Contains(const std::string& id) const { return ids.contains(id); }
  std::set<std::string> ids;
};

}

struct Profile {
  extensions::Extension extension{"reader"};
  extensions::ExtensionSet enabled;
  extensions::ExtensionSet disabled;
  extensions::ExtensionSet terminated;
  bool may_modify = true;
  bool must_remain_disabled = false;
  bool null_registry = false;
  bool null_system = false;
  bool null_policy = false;
  bool null_delegate = false;
  bool last_reload_path_empty = false;
  int reloads = 0;
  int enables = 0;
  int disables = 0;
};

namespace extensions {

class ExtensionRegistry {
 public:
  explicit ExtensionRegistry(Profile* profile) : profile_(profile) {}
  static ExtensionRegistry* Get(Profile* profile) {
    if (!profile || profile->null_registry) {
      return nullptr;
    }
    static ExtensionRegistry registry(nullptr);
    registry.profile_ = profile;
    return &registry;
  }
  const ExtensionSet& enabled_extensions() const { return profile_->enabled; }
  const ExtensionSet& terminated_extensions() const {
    return profile_->terminated;
  }

 private:
  Profile* profile_;
};

class ManagementPolicy {
 public:
  bool MustRemainDisabled(const Extension*, std::nullptr_t) const {
    return remain_disabled;
  }
  bool remain_disabled = false;
};

class ExtensionSystem {
 public:
  static ExtensionSystem* Get(Profile* profile) {
    if (!profile || profile->null_system) {
      return nullptr;
    }
    static ExtensionSystem system;
    system.null_policy_ = profile->null_policy;
    system.policy_.remain_disabled = profile->must_remain_disabled;
    return &system;
  }
  ManagementPolicy* management_policy() {
    return null_policy_ ? nullptr : &policy_;
  }

 private:
  bool null_policy_ = false;
  ManagementPolicy policy_;
};

class ManagementAPIDelegate {
 public:
  void DisableExtension(Profile* profile,
                        std::nullptr_t,
                        const std::string& id,
                        disable_reason::DisableReason) const {
    ++profile->disables;
    profile->enabled.ids.erase(id);
    profile->terminated.ids.erase(id);
    profile->disabled.ids.insert(id);
  }
};

}

namespace ardia {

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

class Call {
 public:
  Call(Profile* profile, std::string id, bool enabled, Outcome* outcome)
      : profile_(profile),
        id_(std::move(id)),
        enabled_(enabled),
        outcome_(outcome) {}
  Profile* profile() const { return profile_; }
  std::string String(const char*) const { return id_; }
  bool Bool(const char*) const { return enabled_; }
  Reply TakeReply() { return Reply(outcome_); }

 private:
  Profile* profile_;
  std::string id_;
  bool enabled_;
  Outcome* outcome_;
};

const extensions::Extension* Find(Profile* profile, const std::string& id) {
  return id == profile->extension.id() ? &profile->extension : nullptr;
}

bool UserMayModify(Profile* profile, const extensions::Extension*) {
  return profile->may_modify;
}

const extensions::ManagementAPIDelegate* ManagementDelegate(Profile* profile) {
  if (!profile || profile->null_delegate) {
    return nullptr;
  }
  static const extensions::ManagementAPIDelegate delegate;
  return &delegate;
}

class ExtensionsState {
 public:
  explicit ExtensionsState(Profile* profile) : profile_(profile) {}
  void Enable(const extensions::Extension* extension, Reply reply) {
    ++profile_->enables;
    if (profile_->disabled.ids.erase(extension->id())) {
      profile_->enabled.ids.insert(extension->id());
    }
    reply.Ok();
  }

 private:
  Profile* profile_;
};

template <typename T>
T StateFor(Profile* profile) {
  return T(profile);
}

void ReloadExtension(Profile* profile,
                     const extensions::Extension* extension,
                     const base::FilePath& requested_path,
                     Reply reply) {
  ++profile->reloads;
  profile->last_reload_path_empty = requested_path.empty();
  profile->terminated.ids.erase(extension->id());
  profile->enabled.ids.insert(extension->id());
  reply.Ok();
}

}

#define AC_PROFILE_CALL(name) void name(ardia::Call& call)
#include "set_enabled.inc"

namespace {

int failures = 0;

void Expect(bool ok, const char* scenario, const char* what) {
  if (!ok) {
    ++failures;
    std::printf("FAIL %s: %s\n", scenario, what);
  }
}

ardia::Outcome SetFor(Profile& profile, const std::string& id, bool enabled) {
  ardia::Outcome outcome;
  ardia::Call call(&profile, id, enabled, &outcome);
  ac_extensions_set_enabled(call);
  return outcome;
}

ardia::Outcome Set(Profile& profile, bool enabled) {
  return SetFor(profile, "reader", enabled);
}

void StoppedTurnsOn() {
  const char* name = "a stopped extension is turned on";
  Profile profile;
  profile.terminated.ids.insert("reader");
  const ardia::Outcome outcome = Set(profile, true);
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "answers once");
  Expect(profile.reloads == 1, name, "reloads it");
  Expect(profile.last_reload_path_empty, name, "uses empty reload path");
  Expect(profile.enables == 0 && profile.disables == 0, name,
         "does not enable or disable");
  Expect(profile.enabled.Contains("reader"), name, "runs again");
}

void StoppedTurnsOff() {
  const char* name = "a stopped extension is turned off";
  Profile profile;
  profile.terminated.ids.insert("reader");
  const ardia::Outcome outcome = Set(profile, false);
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "answers once");
  Expect(profile.reloads == 0 && profile.disables == 1, name,
         "disables instead of reloading");
  Expect(profile.disabled.Contains("reader"), name, "is off");
}

void RunningTurnsOff() {
  const char* name = "a running extension is turned off";
  Profile profile;
  profile.enabled.ids.insert("reader");
  const ardia::Outcome outcome = Set(profile, false);
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "answers once");
  Expect(profile.reloads == 0 && profile.disables == 1, name, "disables it");
  Expect(!profile.enabled.Contains("reader") &&
             profile.disabled.Contains("reader"),
         name, "is off");
}

void RunningStaysOn() {
  const char* name = "a running extension is turned on";
  Profile profile;
  profile.enabled.ids.insert("reader");
  const ardia::Outcome outcome = Set(profile, true);
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "answers once");
  Expect(profile.reloads == 0 && profile.enables == 0, name, "is left alone");
}

void DisabledStaysOff() {
  const char* name = "a disabled extension is turned off";
  Profile profile;
  profile.disabled.ids.insert("reader");
  const ardia::Outcome outcome = Set(profile, false);
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "answers once");
  Expect(profile.reloads == 0 && profile.enables == 0 && profile.disables == 0,
         name, "is left alone");
}

void DisabledTurnsOn() {
  const char* name = "a disabled extension is turned on";
  Profile profile;
  profile.disabled.ids.insert("reader");
  const ardia::Outcome outcome = Set(profile, true);
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "answers once");
  Expect(profile.reloads == 0 && profile.enables == 1, name,
         "goes through the usual checks");
}

void PolicyStillRefuses() {
  const char* name = "a stopped extension the person can't change";
  Profile profile;
  profile.terminated.ids.insert("reader");
  profile.may_modify = false;
  Expect(!Set(profile, true).error.empty(), name, "is refused");
  profile.may_modify = true;
  profile.must_remain_disabled = true;
  Expect(!Set(profile, true).error.empty(), name, "stays off by policy");
  Expect(profile.reloads == 0, name, "isn't reloaded");
}

void MissingExtensionRefused() {
  const char* name = "a missing extension";
  Profile profile;
  const ardia::Outcome outcome = SetFor(profile, "missing", true);
  Expect(outcome.answers == 1 && !outcome.error.empty(), name, "is refused");
  Expect(profile.reloads == 0 && profile.enables == 0 && profile.disables == 0,
         name, "does nothing");
}

void NullServiceGuardsFailClosed() {
  const char* name = "missing profile services";
  {
    Profile profile;
    profile.terminated.ids.insert("reader");
    profile.null_registry = true;
    const ardia::Outcome outcome = Set(profile, true);
    Expect(outcome.answers == 1 && !outcome.error.empty(), name,
           "null registry fails closed");
    Expect(profile.reloads == 0 && profile.enables == 0 &&
               profile.disables == 0,
           name, "null registry does nothing");
  }
  {
    Profile profile;
    profile.terminated.ids.insert("reader");
    profile.null_system = true;
    const ardia::Outcome outcome = Set(profile, true);
    Expect(outcome.answers == 1 && !outcome.error.empty(), name,
           "null system fails closed");
    Expect(profile.reloads == 0, name, "null system does not reload");
  }
  {
    Profile profile;
    profile.terminated.ids.insert("reader");
    profile.null_policy = true;
    const ardia::Outcome outcome = Set(profile, true);
    Expect(outcome.answers == 1 && !outcome.error.empty(), name,
           "null policy fails closed");
    Expect(profile.reloads == 0, name, "null policy does not reload");
  }
  {
    Profile profile;
    profile.terminated.ids.insert("reader");
    profile.null_delegate = true;
    const ardia::Outcome outcome = Set(profile, false);
    Expect(outcome.answers == 1 && !outcome.error.empty(), name,
           "null delegate fails closed");
    Expect(profile.disables == 0, name, "null delegate does not disable");
  }
}

}

int main() {
  StoppedTurnsOn();
  StoppedTurnsOff();
  RunningTurnsOff();
  RunningStaysOn();
  DisabledStaysOff();
  DisabledTurnsOn();
  PolicyStillRefuses();
  MissingExtensionRefused();
  NullServiceGuardsFailClosed();
  if (failures) {
    return 1;
  }
  std::puts("extension enable scenarios passed");
  return 0;
}
