#include <cstddef>
#include <cstdio>
#include <set>
#include <string>
#include <utility>

namespace base {
class FilePath {};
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
  int reloads = 0;
  int enables = 0;
};

namespace extensions {

class ExtensionRegistry {
 public:
  explicit ExtensionRegistry(Profile* profile) : profile_(profile) {}
  static ExtensionRegistry* Get(Profile* profile) {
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
    static ExtensionSystem system;
    system.policy_.remain_disabled = profile->must_remain_disabled;
    return &system;
  }
  ManagementPolicy* management_policy() { return &policy_; }

 private:
  ManagementPolicy policy_;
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

struct Delegate {
  void DisableExtension(Profile* profile,
                        std::nullptr_t,
                        const std::string& id,
                        extensions::disable_reason::DisableReason) const {
    profile->enabled.ids.erase(id);
    profile->terminated.ids.erase(id);
    profile->disabled.ids.insert(id);
  }
};

const Delegate* ManagementDelegate(Profile*) {
  static const Delegate delegate;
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
                     const base::FilePath&,
                     Reply reply) {
  ++profile->reloads;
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

ardia::Outcome Set(Profile& profile, bool enabled) {
  ardia::Outcome outcome;
  ardia::Call call(&profile, "reader", enabled, &outcome);
  ac_extensions_set_enabled(call);
  return outcome;
}

void StoppedTurnsOn() {
  const char* name = "a stopped extension is turned on";
  Profile profile;
  profile.terminated.ids.insert("reader");
  const ardia::Outcome outcome = Set(profile, true);
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "answers once");
  Expect(profile.reloads == 1, name, "reloads it");
  Expect(profile.enabled.Contains("reader"), name, "runs again");
}

void StoppedTurnsOff() {
  const char* name = "a stopped extension is turned off";
  Profile profile;
  profile.terminated.ids.insert("reader");
  const ardia::Outcome outcome = Set(profile, false);
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "answers once");
  Expect(profile.reloads == 0, name, "doesn't reload it");
  Expect(profile.disabled.Contains("reader"), name, "is off");
}

void RunningStaysOn() {
  const char* name = "a running extension is turned on";
  Profile profile;
  profile.enabled.ids.insert("reader");
  const ardia::Outcome outcome = Set(profile, true);
  Expect(outcome.answers == 1 && outcome.error.empty(), name, "answers once");
  Expect(profile.reloads == 0 && profile.enables == 0, name, "is left alone");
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

}

int main() {
  StoppedTurnsOn();
  StoppedTurnsOff();
  RunningStaysOn();
  DisabledTurnsOn();
  PolicyStillRefuses();
  if (failures) {
    return 1;
  }
  std::puts("extension enable scenarios passed");
  return 0;
}
