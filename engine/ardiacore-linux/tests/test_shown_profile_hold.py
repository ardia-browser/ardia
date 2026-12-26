import pathlib
import tempfile
import unittest

from support import LINUX, compile_and_run, method

HOST = (LINUX / 'ac_linux_app_host.cc').read_text()

HARNESS = r'''
#include <cassert>
#include <cstdint>
#include <cstdio>
#include <map>
#include <memory>
#include <set>
#include <string>
#include <utility>
#include <vector>

struct Profile {
  int keep_alives = 0;
  bool private_session = false;
  bool shutting_down = false;
  bool deleting = false;
  bool IsOffTheRecord() const { return private_session; }
  bool ShutdownStarted() const { return shutting_down; }
  const Profile* GetPath() const { return this; }
};
namespace ardia { bool IsProfileDeletionPending(const Profile* path) { return path->deleting; } }
struct BrowserProcess {
  bool quitting = false;
  bool IsShuttingDown() const { return quitting; }
} process;
BrowserProcess* g_browser_process = &process;
enum class ProfileKeepAliveOrigin { kBrowserWindow };
struct ScopedProfileKeepAlive {
  explicit ScopedProfileKeepAlive(Profile* profile) : profile_(profile) { ++profile_->keep_alives; }
  ~ScopedProfileKeepAlive() { --profile_->keep_alives; }
  static std::unique_ptr<ScopedProfileKeepAlive> TryAcquire(Profile* profile, ProfileKeepAliveOrigin) {
    return std::make_unique<ScopedProfileKeepAlive>(profile);
  }
  const Profile* profile() const { return profile_; }
  Profile* profile_;
};
namespace linux_app { bool IsHiddenParent(uint64_t window) { return window >= 100; } }
struct AttachedWindows {
  std::set<uint64_t> windows{1, 2, 100};
  bool Contains(uint64_t window) const { return windows.contains(window); }
};
struct Host {
  AttachedWindows attached_windows_;
  std::map<Profile*, std::string> profile_names_;
  std::map<uint64_t, std::unique_ptr<ScopedProfileKeepAlive>> shown_profiles_;
@METHODS@
};

int main() {
  Profile work, home, hidden, private_profile, dying, late;
  Host host;
  host.HoldShownProfile(1, &work);
  host.HoldShownProfile(1, &work);
  host.HoldShownProfile(2, &work);
  assert(work.keep_alives == 2);
  host.HoldShownProfile(1, &home);
  assert(work.keep_alives == 1 && home.keep_alives == 1);

  work.deleting = true;
  host.ForgetProfile(&work);
  assert(work.keep_alives == 0 && home.keep_alives == 1);
  host.HoldShownProfile(2, &work);
  assert(work.keep_alives == 0);

  private_profile.private_session = true;
  dying.shutting_down = true;
  host.HoldShownProfile(100, &hidden);
  host.HoldShownProfile(3, &hidden);
  host.HoldShownProfile(2, &private_profile);
  host.HoldShownProfile(2, &dying);
  process.quitting = true;
  host.HoldShownProfile(2, &late);
  assert(hidden.keep_alives + private_profile.keep_alives + dying.keep_alives + late.keep_alives == 0);
  std::puts("ok");
}
'''


class ShownProfileHoldTest(unittest.TestCase):
    def test_a_window_holds_the_profile_it_shows_and_lets_a_deleted_one_go(self):
        methods = '\n'.join(method(HOST, signature) for signature in (
            'void ForgetProfile(Profile* profile)',
            'void HoldShownProfile(uint64_t window, Profile* profile)',
            'void ReleaseShownProfile(const Profile* profile)'))
        with tempfile.TemporaryDirectory() as folder:
            source = pathlib.Path(folder) / 'hold.cc'
            source.write_text(HARNESS.replace('@METHODS@', methods))
            self.assertEqual(compile_and_run(self, 'shown-profile-hold', [source]), 'ok\n')

    def test_showing_a_tab_takes_the_hold_and_detaching_the_window_drops_it(self):
        shown = method(HOST, 'base::DictValue ShowTab(const base::DictValue& args, uint64_t parent)')
        self.assertIn('HoldShownProfile(parent, browser->GetProfile());', shown)
        self.assertIn('shown_profiles_.extract(window_handle);', method(HOST, 'void DetachWindow(uint64_t window_handle)'))


if __name__ == '__main__':
    unittest.main()
