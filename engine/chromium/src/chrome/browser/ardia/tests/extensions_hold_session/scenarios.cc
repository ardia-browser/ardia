#include "fake_chromium.h"

AC_PROFILE_CALL(ac_extensions_hold_session);

namespace {

using ardia::Answers;

enum class Privacy { kNone, kRequired, kOptional };

int failures = 0;

void Expect(bool ok, const char* what) {
  if (!ok) {
    std::printf("FAIL %s\n", what);
    ++failures;
  }
}

struct World {
  World() { profile.session = &session; }

  void Add(std::string id,
           extensions::Location location,
           Privacy privacy,
           std::vector<std::string> session_keys) {
    extensions::Extension extension;
    extension.id_ = id;
    extension.location_ = location;
    if (privacy == Privacy::kRequired) {
      extension.required_.apis_.held_.push_back(
          extensions::mojom::APIPermissionID::kPrivacy);
    } else if (privacy == Privacy::kOptional) {
      extension.optional_.apis_.held_.push_back(
          extensions::mojom::APIPermissionID::kPrivacy);
    }
    profile.enabled.items.push_back(std::move(extension));
    if (!session_keys.empty()) {
      session.keys_by_extension[id] = std::move(session_keys);
    }
  }

  std::string Ask() {
    ardia::Call call(&profile, &answers);
    ac_extensions_hold_session(call);
    return answers.empty() ? std::string() : answers.back();
  }

  Answers answers;
  extensions::SessionStorageManager session;
  Profile profile;
};

void ARequiredPrivacyExtensionHoldingSessionDataHolds() {
  World world;
  world.Add("onepassword", extensions::Location::kInternal, Privacy::kRequired,
            {"unlock"});
  Expect(world.Ask() == "holds=true",
         "a non-component extension that requires privacy and holds session "
         "data holds");
}

void AnOptionalPrivacyExtensionHoldingSessionDataHolds() {
  World world;
  world.Add("bitwarden", extensions::Location::kInternal, Privacy::kOptional,
            {"vaultKey"});
  Expect(world.Ask() == "holds=true",
         "optional privacy counts: a vault extension with session data holds");
}

void TheComponentBlockerNeverHolds() {
  World world;
  world.Add("ublock", extensions::Location::kComponent, Privacy::kRequired,
            {"netCache"});
  Expect(world.Ask() == "holds=false",
         "the bundled component blocker never holds the profile");
}

void AnEmptySessionDoesNotHold() {
  World world;
  world.Add("onepassword", extensions::Location::kInternal, Privacy::kRequired,
            {});
  Expect(world.Ask() == "holds=false",
         "a privacy extension with empty session does not hold");
}

void AnExtensionWithoutPrivacyDoesNotHold() {
  World world;
  world.Add("darkreader", extensions::Location::kInternal, Privacy::kNone,
            {"theme"});
  Expect(world.Ask() == "holds=false",
         "an extension that never declares privacy does not hold");
}

void AComponentBlockerBesideAPlainExtensionIsFree() {
  World world;
  world.Add("ublock", extensions::Location::kComponent, Privacy::kRequired,
            {"netCache"});
  world.Add("darkreader", extensions::Location::kInternal, Privacy::kNone,
            {"theme"});
  Expect(world.Ask() == "holds=false",
         "a component blocker plus a non-privacy extension does not hold");
}

void AMissingSessionManagerIsAnError() {
  World world;
  world.profile.session = nullptr;
  world.Add("onepassword", extensions::Location::kInternal, Privacy::kRequired,
            {"unlock"});
  Expect(world.Ask() == "error=extension session storage could not be read",
         "no session manager is answered as an error, not false");
}

}

int main() {
  ARequiredPrivacyExtensionHoldingSessionDataHolds();
  AnOptionalPrivacyExtensionHoldingSessionDataHolds();
  TheComponentBlockerNeverHolds();
  AnEmptySessionDoesNotHold();
  AnExtensionWithoutPrivacyDoesNotHold();
  AComponentBlockerBesideAPlainExtensionIsFree();
  AMissingSessionManagerIsAnError();
  if (failures) {
    return 1;
  }
  std::printf("extensions hold session scenarios passed\n");
  return 0;
}
