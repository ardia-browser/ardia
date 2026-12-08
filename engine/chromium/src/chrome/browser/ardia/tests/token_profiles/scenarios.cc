#include <cstdio>
#include <optional>
#include <string>
#include <vector>

#include "chrome/browser/ardia/ac_cli_token_profiles.h"

namespace {

int g_failures = 0;

void Expect(bool condition, const char* what) {
  if (!condition) {
    std::printf("FAIL: %s\n", what);
    ++g_failures;
  }
}

void EveryProfileIsReachableUntilSomeAreChosen() {
  ardia::TokenProfiles profiles;
  Expect(profiles.all(), "a fresh engine lets tokens reach every profile");
  Expect(profiles.Allows("Default"), "the default profile is reachable");
  Expect(profiles.Allows("Profile 7"), "any profile is reachable");
}

void OnlyTheChosenFoldersAreReachable() {
  ardia::TokenProfiles profiles;
  Expect(profiles.Set(std::vector<std::string>{"Profile agents"}) == true,
         "choosing profiles is a change");
  Expect(!profiles.all(), "the choice limits tokens");
  Expect(profiles.Allows("Profile agents"), "the chosen folder is reachable");
  Expect(!profiles.Allows("Default"), "the default profile isn't");
  Expect(!profiles.Allows("Profile new"), "a profile made later isn't");
  Expect(!profiles.Allows(""), "a context with no folder isn't");
  Expect(!profiles.Allows("Profile agents/.."), "a path inside it isn't");
  Expect(profiles.Set(std::vector<std::string>{"Profile agents"}) == false,
         "the same choice again is no change");
  Expect(profiles.Set(std::nullopt) == true, "going back to all is a change");
  Expect(profiles.all() && profiles.Allows("Default"),
         "after going back every profile is reachable again");
}

void ChoosingNoProfileReachesNone() {
  ardia::TokenProfiles profiles;
  Expect(profiles.Set(std::vector<std::string>{}) == true,
         "an empty choice is a change");
  Expect(!profiles.all(), "an empty choice still limits");
  Expect(!profiles.Allows("Default"), "no profile is reachable");
}

void HostileFoldersAreRefusedAndChangeNothing() {
  ardia::TokenProfiles profiles;
  profiles.Set(std::vector<std::string>{"Default"});
  for (const char* bad : {"", ".", "..", "a/b", "a\\b"}) {
    Expect(!profiles.Set(std::vector<std::string>{"Profile 2", bad}),
           "a folder that isn't one plain name is refused");
  }
  Expect(!profiles.Set(std::vector<std::string>{std::string(256, 'a')}),
         "an overlong folder is refused");
  Expect(!profiles.Set(std::vector<std::string>{std::string("a\0b", 3)}),
         "a folder with a NUL is refused");
  Expect(!profiles.Set(std::vector<std::string>(257, "Profile 2")),
         "too many folders are refused");
  Expect(profiles.Allows("Default") && !profiles.Allows("Profile 2"),
         "a refused choice leaves the last one in place");
}

}

int main() {
  EveryProfileIsReachableUntilSomeAreChosen();
  OnlyTheChosenFoldersAreReachable();
  ChoosingNoProfileReachesNone();
  HostileFoldersAreRefusedAndChangeNothing();
  if (g_failures) {
    std::printf("%d failures\n", g_failures);
    return 1;
  }
  std::printf("token profile scenarios passed\n");
  return 0;
}
