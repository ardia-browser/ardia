from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
NAME = 'chromium-extension-content-verification.patch'
PATCH = REPO / 'engine/patches' / NAME
SERIES = REPO / 'engine/patches/series'
SOURCE = 'chrome/browser/extensions/chrome_content_verifier_delegate.cc'
HEADER = 'chrome/browser/extensions/chrome_content_verifier_delegate.h'

INCLUDES = '''#include "build/config/chromebox_for_meetings/buildflags.h"
#include "chrome/browser/extensions/corrupted_extension_reinstaller.h"
#include "chrome/browser/extensions/extension_management.h"
#include "chrome/common/chrome_switches.h"
#include "chrome/common/extensions/extension_constants.h"
#include "extensions/browser/disable_reason.h"
'''

DEFAULT_MODE = '''#if BUILDFLAG(GOOGLE_CHROME_BRANDING)
  experiment_value = VerifyInfo::Mode::ENFORCE_STRICT;
#else
  experiment_value = VerifyInfo::Mode::NONE;
#endif
  const std::string group =
      base::FieldTrialList::FindFullName(kContentVerificationExperimentName);
'''

VERIFY_FAILED = '''  const bool should_disable = info.mode >= VerifyInfo::Mode::ENFORCE;
  // Configuration when we should repair extension, but not disable it, is
  // invalid.
  CHECK(!info.should_repair || should_disable, base::NotFatalUntil::M161);

  if (!should_disable) {
    if (!would_be_disabled_ids_.contains(extension_id)) {
      would_be_disabled_ids_.insert(extension_id);
    }
    return;
  }

  if (info.should_repair) {
    if (corrupted_extension_reinstaller->IsReinstallForCorruptionExpected(
            extension_id))
      return;
    corrupted_extension_reinstaller->ExpectReinstallForCorruption(
        extension_id,
        info.is_from_webstore
            ? CorruptedExtensionReinstaller::PolicyReinstallReason::
                  CORRUPTION_DETECTED_WEBSTORE
            : CorruptedExtensionReinstaller::PolicyReinstallReason::
                  CORRUPTION_DETECTED_NON_WEBSTORE,
        extension->location());
    registrar->DisableExtension(extension_id,
                                {disable_reason::DISABLE_CORRUPTED});
    // Attempt to reinstall.
    corrupted_extension_reinstaller->NotifyExtensionDisabledDueToCorruption();
    return;
  }

  CHECK(should_disable, base::NotFatalUntil::M161);
  registrar->DisableExtension(extension_id,
                              {disable_reason::DISABLE_CORRUPTED});
  ExtensionPrefs::Get(context_)->IncrementPref(kCorruptedDisableCount);
  base::UmaHistogramEnumeration("Extensions.CorruptExtensionDisabledReason",
                                reason, ContentVerifyJob::FAILURE_REASON_MAX);
}
'''

MEMBERS = '''  // reinstall in the future. See https://crbug.com/40625642#comment23 for
  // details.
  std::set<ExtensionId> would_be_reinstalled_ids_;
};

}  // namespace extensions
'''

CHROMIUM_159 = {
    SOURCE: ((23, INCLUDES), (106, DEFAULT_MODE), (261, VERIFY_FAILED)),
    HEADER: ((131, MEMBERS),),
}

HARNESS = '''#include <iostream>
#include <optional>
#include <set>
#include <string>
#define BUILDFLAG(flag) (BUILDFLAG_##flag)
#define CHECK(condition, ...) ((condition) ? (void)0 : std::abort())
using ExtensionId = std::string;
void log(const std::string& what) { std::cout << what << "\\n"; }
struct VerifyInfo { enum Mode { NONE, BOOTSTRAP, ENFORCE, ENFORCE_STRICT }; Mode mode; bool is_from_webstore, should_repair; };
namespace disable_reason { enum Reason { DISABLE_CORRUPTED }; }
namespace base { struct NotFatalUntil { enum { M161 }; }; template <class... A> void UmaHistogramEnumeration(A...) {} }
struct ContentVerifyJob { enum { FAILURE_REASON_MAX }; };
constexpr int kCorruptedDisableCount = 0;
struct ExtensionPrefs { static ExtensionPrefs* Get(int) { static ExtensionPrefs prefs; return &prefs; } void IncrementPref(int) {} };
struct Extension { int location() const { return 1; } };
struct Registrar { void DisableExtension(const ExtensionId& id, std::set<disable_reason::Reason>) { log("off " + id); } };
struct CorruptedExtensionReinstaller {
  enum class PolicyReinstallReason { CORRUPTION_DETECTED_WEBSTORE, CORRUPTION_DETECTED_NON_WEBSTORE };
  bool IsReinstallForCorruptionExpected(const ExtensionId&) { return false; }
  void ExpectReinstallForCorruption(const ExtensionId& id, std::optional<PolicyReinstallReason> reason, int) { log((reason ? "policy repair " : "repair ") + id); }
  void NotifyExtensionDisabledDueToCorruption() { log("policy check"); }
};
bool updates = true;
struct ExtensionUpdater {
  static ExtensionUpdater* Get(int) { static ExtensionUpdater updater; return &updater; }
  bool enabled() const { return updates; }
  void CheckSoon() { log("check"); }
};
struct Delegate {
  int context_ = 0;
  std::set<ExtensionId> would_be_disabled_ids_;
%(members)s
  VerifyInfo::Mode GetDefaultMode() {
    VerifyInfo::Mode experiment_value;
%(default_mode)s
    return experiment_value;
  }
  void Fail(const ExtensionId& extension_id, bool is_from_webstore = true, bool should_repair = false) {
    const VerifyInfo info{GetDefaultMode(), is_from_webstore, should_repair};
    Extension copy;
    const Extension* extension = &copy;
    Registrar registrar_, *registrar = &registrar_;
    CorruptedExtensionReinstaller reinstaller, *corrupted_extension_reinstaller = &reinstaller;
    const int reason = 0;
%(verify_failed)s
};
int main() {
  Delegate delegate;
  log("store"); delegate.Fail("a");
  log("again"); delegate.Fail("a");
  log("another"); delegate.Fail("b");
  updates = false;
  log("no updates"); delegate.Fail("c");
  if (delegate.GetDefaultMode() == VerifyInfo::NONE) return 0;
  log("policy"); delegate.Fail("d", true, true);
}
'''


class ExtensionContentVerification(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        for name, excerpts in CHROMIUM_159.items():
            lines = []
            for start, text in excerpts:
                lines += [''] * (start - 1 - len(lines)) + text.splitlines()
            target = self.folder / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text('\n'.join(lines) + '\n')

    def run_delegate(self, branded=0):
        source, header = (self.folder / SOURCE).read_text(), (self.folder / HEADER).read_text()
        code, binary = self.folder / 'delegate.cc', self.folder / 'delegate'
        code.write_text(HARNESS % {
            'default_mode': source[source.index('#if BUILDFLAG(GOOGLE_CHROME_BRANDING)'):source.index('  const std::string group')],
            'verify_failed': source[source.index('  const bool should_disable'):],
            'members': header[header.index('  std::set<ExtensionId> would_be_reinstalled_ids_'):header.index('};')],
        })
        subprocess.run([shutil.which('clang++') or 'c++', '-std=c++20', f'-DBUILDFLAG_GOOGLE_CHROME_BRANDING={branded}',
                        str(code), '-o', str(binary)], check=True)
        return subprocess.run([str(binary)], check=True, capture_output=True, text=True).stdout.split('\n')[:-1]

    def patch(self):
        subprocess.run(['git', 'apply', str(PATCH)], cwd=self.folder, check=True)

    def test_every_desktop_platform_gets_the_patch(self):
        lines = [line.split() for line in SERIES.read_text().splitlines() if NAME in line]
        self.assertEqual(lines, [['chromium', NAME]])

    def test_unbranded_chromium_leaves_a_changed_extension_on(self):
        self.assertEqual(self.run_delegate(), ['store', 'again', 'another', 'no updates'])

    def test_a_changed_store_extension_is_turned_off_and_repaired_once(self):
        self.patch()
        for branded in (0, 1):
            self.assertEqual(self.run_delegate(branded), [
                'store', 'repair a', 'off a', 'check',
                'again', 'off a',
                'another', 'repair b', 'off b', 'check',
                'no updates', 'off c',
                'policy', 'policy repair d', 'off d', 'policy check',
            ])


if __name__ == '__main__':
    unittest.main()
