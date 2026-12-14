#include <cstdio>
#include <string>

#include "prelude.h"

namespace helium_before {
#include "before.inc"
}

namespace ardia_after {
#include "after.inc"
}

namespace {

int checks = 0;
int failures = 0;

void ExpectEq(const std::string& got,
              const std::string& want,
              const char* label) {
  ++checks;
  if (got == want) {
    return;
  }
  ++failures;
  std::printf("FAIL %s: got %s, want %s\n", label, got.c_str(), want.c_str());
}

void ExpectBool(bool got, bool want, const char* label) {
  ++checks;
  if (got == want) {
    return;
  }
  ++failures;
  std::printf("FAIL %s: got %s, want %s\n", label, got ? "true" : "false",
              want ? "true" : "false");
}

}

int main() {
  {
    PrefService prefs;
    prefs.SetBoolean("browser.enable_spellchecking", true);
    prefs.SetBoolean(prefs::kHeliumServicesEnabled, false);
    prefs.SetBoolean(prefs::kHeliumServicesConsented, false);
    prefs.SetBoolean(prefs::kHeliumSpellcheckEnabled, false);
    prefs.SetString(prefs::kHeliumServicesOrigin, "https://override.example");

    ExpectEq(
        helium_before::GetSpellcheckURL(prefs).Resolve("en-US-10-2.bdic").spec(),
        "https://services-disabled.qjz9zk/en-US-10-2.bdic",
        "reverted GetSpellcheckURL stays unresolvable when spellcheck enabled");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).spec(),
        "https://redirector.gvt1.com/edgedl/chrome/dict/",
        "patched GetSpellcheckURL returns Chromium dictionary base URL");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).Resolve("en-US-10-2.bdic").spec(),
        "https://redirector.gvt1.com/edgedl/chrome/dict/en-US-10-2.bdic",
        "patched GetSpellcheckURL resolves en-US bdic");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).Resolve("pt-BR-3-1.bdic").spec(),
        "https://redirector.gvt1.com/edgedl/chrome/dict/pt-BR-3-1.bdic",
        "patched GetSpellcheckURL resolves pt-BR bdic");
  }

  {
    PrefService prefs;
    prefs.SetBoolean("browser.enable_spellchecking", false);
    prefs.SetBoolean(prefs::kHeliumServicesEnabled, true);
    prefs.SetBoolean(prefs::kHeliumServicesConsented, true);
    prefs.SetBoolean(prefs::kHeliumSpellcheckEnabled, true);

    ExpectBool(ardia_after::ShouldAccessServices(prefs), false,
               "ShouldAccessServices stays false");
    ExpectBool(ardia_after::ShouldAccessDictionaryService(prefs), false,
               "ShouldAccessDictionaryService is false when spellcheck off");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).spec(),
        "https://services-disabled.qjz9zk",
        "patched GetSpellcheckURL returns dummy URL when spellcheck disabled");
  }

  {
    PrefService prefs;
    ExpectBool(ardia_after::ShouldAccessDictionaryService(prefs), false,
               "ShouldAccessDictionaryService is false when pref unregistered");
    ExpectEq(
        ardia_after::GetSpellcheckURL(prefs).spec(),
        "https://services-disabled.qjz9zk",
        "patched GetSpellcheckURL returns dummy URL when pref unregistered");

    prefs.SetInt("browser.enable_spellchecking", 1);
    ExpectBool(ardia_after::ShouldAccessDictionaryService(prefs), false,
               "ShouldAccessDictionaryService is false on non-bool pref");
  }

  {
    PrefService prefs;
    prefs.SetBoolean("browser.enable_spellchecking", true);
    prefs.SetBoolean(prefs::kHeliumServicesEnabled, true);
    prefs.SetBoolean(prefs::kHeliumServicesConsented, true);
    prefs.SetBoolean(prefs::kHeliumSpellcheckEnabled, true);

    ExpectBool(helium_before::ShouldAccessServices(prefs), false,
               "reverted ShouldAccessServices is false");
    ExpectEq(
        helium_before::GetSpellcheckURL(prefs).spec(),
        "https://services-disabled.qjz9zk",
        "reverted GetSpellcheckURL stays disabled even with Helium prefs true");
    ExpectBool(ardia_after::ShouldAccessServices(prefs), false,
               "patched ShouldAccessServices stays false");
    ExpectBool(ardia_after::ShouldAccessDictionaryService(prefs), true,
               "patched ShouldAccessDictionaryService is true when enabled");
  }

  std::printf("spellcheck dictionary: %d checks, %d failures\n", checks,
              failures);
  return failures == 0 ? 0 : 1;
}
