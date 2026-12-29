import pathlib
import tempfile
import unittest

from support import LINUX, compile_and_run, method

HOST = (LINUX / 'ac_linux_app_host.cc').read_text()

HARNESS = r'''
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <deque>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

void Check(bool passed, const char* failure) {
  if (!passed) {
    std::puts(failure);
    std::exit(1);
  }
}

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
  void Detach(uint64_t window) { windows.erase(window); }
  std::set<uint64_t> Snapshot() const { return windows; }
  void Clear() { windows.clear(); }
};
struct Lifecycle { bool OnUiThread() const { return true; } };
Lifecycle TheLifecycle() { return {}; }
namespace ardia::linux_password { void HostWindowGone(uint64_t) {} }
bool X11WindowIsDescendantOf(uint32_t, uint32_t) { return false; }
void ReparentX11WindowToRoot(uint32_t) {}
void ForgetWaylandHost(uint64_t) {}

namespace base {
struct DictValue {
  std::string error;
  std::optional<bool> FindBool(std::string_view) const { return std::nullopt; }
  std::optional<double> FindDouble(std::string_view) const { return std::nullopt; }
};
}
std::string StringArg(const base::DictValue&, std::string_view) { return "tab"; }
base::DictValue OkDict() { return {}; }
base::DictValue ErrorDict(const char* error) { return {error}; }
namespace content {
enum class Visibility { VISIBLE };
struct WebContents { void UpdateWebContentsVisibility(Visibility) {} };
}
struct TabStripModel {
  static constexpr int kNoTab = -1;
  int GetIndexOfWebContents(content::WebContents*) const { return 0; }
  int active_index() const { return 0; }
  void ActivateTabAt(int) {}
};
namespace ui {
struct BaseWindow {
  bool IsVisible() const { return true; }
  void ShowInactive() {}
};
}
struct Browser {
  explicit Browser(Profile* shown) : profile(shown), own(shown) {}
  Profile* profile;
  ScopedProfileKeepAlive own;
  content::WebContents contents;
  TabStripModel model;
  ui::BaseWindow window;
  Profile* GetProfile() { return profile; }
  TabStripModel* GetTabStripModel() { return &model; }
  ui::BaseWindow* GetWindow() { return &window; }
};
struct PageWindow { void SetPagePaused(bool) {} };
PageWindow* PageWindowHost(Browser*) { return nullptr; }
struct FrameRect { int width = 0; int height = 0; };
std::optional<FrameRect> ScaleFrameRect(double, double, double, double, bool, double) { return std::nullopt; }
double DeviceScaleForBrowser(Browser*) { return 1; }
uint32_t X11WindowOf(Browser*) { return 7; }
bool IsRunningOnWayland() { return false; }
void* WaylandPageSurfaceOf(Browser*) { return nullptr; }
bool WaylandPageAttachedTo(Browser*, uint64_t) { return false; }
void SetWaylandPageKeyboard(Browser*, bool) {}
namespace ardia::desktop { void EndExtensionPopupOfMovedTab(Browser*) {} }
namespace performance_manager {
struct PageLiveStateDecorator { static void SetIsActiveTab(content::WebContents*, bool) {} };
}
struct KeyboardPages {
  bool Wants(uint64_t, uint64_t) const { return false; }
  void ForgetWindow(uint64_t) {}
};
struct ExtensionWindows {
  void WindowDetached(uint64_t) {}
  void TabShown(uint64_t, content::WebContents*) {}
  void TabPlaced(const std::string&) {}
};

struct Host {
  struct HostedBrowser {
    uint64_t parent = 0;
    std::string shown;
    FrameRect place;
    bool app_owned_placement = false;
    bool drawn_for_cli_hold = false;
    int focus_generation = 0;
    std::optional<int> placement;
    uint32_t placement_window = 0;
  };
  AttachedWindows attached_windows_;
  KeyboardPages wanted_keyboard_pages_;
  ExtensionWindows extension_windows_;
  Browser* open_tab = nullptr;
  std::map<Browser*, HostedBrowser> hosted_;
  std::map<Profile*, std::string> profile_names_;
  std::map<uint64_t, std::unique_ptr<ScopedProfileKeepAlive>> shown_profiles_;
  std::map<uint64_t, std::string> keyboard_wanted_;
  std::map<uint64_t, Browser*> extension_view_browsers_;
  std::set<uint64_t> automation_parents_;
  void CloseExtensionViewsOf(uint64_t) {}
  content::WebContents* FindTab(const std::string&) { return open_tab ? &open_tab->contents : nullptr; }
  Browser* BrowserOf(content::WebContents*) { return open_tab; }
  void HidePage(Browser*, HostedBrowser&, bool) {}
  bool AppAttachedPage(Browser*, uint64_t) { return true; }
  bool PlacePage(uint32_t, uint64_t, const FrameRect&, Browser*, bool) { return true; }
  void ApplyPlacement(Browser*, HostedBrowser&, uint64_t) {}
  void ApplyPageHoles(Browser*, HostedBrowser&, const base::DictValue&) {}
  void NoteShownTabLeft(Browser*, content::WebContents*) {}
  void NoteAppTabLeftForAutoPictureInPicture(content::WebContents*) {}
  void NoteAppTabReturnedForAutoPictureInPicture(content::WebContents*, bool) {}
  void NoteTabInShownSlot(content::WebContents*) {}
  std::optional<bool> ShownByHost(content::WebContents*) { return std::nullopt; }
  void NoteTabShownByHost(content::WebContents*, bool) {}
@METHODS@
};

enum class Action { kShowThenCloseLastTab, kAttach, kDetach, kDetachAll, kDelete, kForget, kDie, kQuit };
struct Step {
  Action action;
  uint64_t window = 0;
  int profile = 0;
};
constexpr uint64_t kWindows[] = {1, 2, 100};

struct World {
  Profile profiles[3];
  Host host;
  std::map<uint64_t, Profile*> held;

  World() {
    process.quitting = false;
    profiles[2].private_session = true;
  }

  void Apply(const Step& step) {
    Profile& profile = profiles[step.profile];
    switch (step.action) {
      case Action::kShowThenCloseLastTab: {
        Browser browser(&profile);
        host.hosted_[&browser];
        host.open_tab = &browser;
        Check(host.ShowTab({}, step.window).error.empty(), "the tab was not shown");
        host.hosted_.erase(&browser);
        host.open_tab = nullptr;
        if (step.window < 100 && host.attached_windows_.Contains(step.window) && held[step.window] != &profile) {
          const bool holdable = !profile.private_session && !profile.shutting_down && !profile.deleting &&
                                !process.quitting;
          held[step.window] = holdable ? &profile : nullptr;
        }
        break;
      }
      case Action::kAttach:
        host.attached_windows_.windows.insert(step.window);
        break;
      case Action::kDetach:
        host.DetachWindow(step.window);
        held.erase(step.window);
        break;
      case Action::kDetachAll:
        host.DetachAllWindows();
        held.clear();
        break;
      case Action::kDelete:
        profile.deleting = true;
        break;
      case Action::kForget:
        host.ForgetProfile(&profile);
        for (auto& [window, shown] : held) {
          if (shown == &profile) {
            shown = nullptr;
          }
        }
        break;
      case Action::kDie:
        profile.shutting_down = true;
        break;
      case Action::kQuit:
        process.quitting = true;
        break;
    }
    Verify();
  }

  const Profile* HeldFor(uint64_t window) const {
    const auto found = host.shown_profiles_.find(window);
    return found != host.shown_profiles_.end() && found->second ? found->second->profile() : nullptr;
  }

  void Verify() {
    int expected[3] = {};
    for (uint64_t window : kWindows) {
      const Profile* wanted = held[window];
      Check(!wanted || HeldFor(window), "the profile was unloaded when its last tab closed");
      Check(HeldFor(window) == wanted, "a window holds a profile it should have let go");
      for (int index = 0; index < 3; ++index) {
        expected[index] += wanted == &profiles[index];
      }
    }
    for (int index = 0; index < 3; ++index) {
      Check(profiles[index].keep_alives == expected[index], "each window holds the profile it shows once");
    }
  }

  std::string State() const {
    std::string state = process.quitting ? "q" : "-";
    for (const Profile& profile : profiles) {
      state += profile.deleting ? 'd' : '-';
      state += profile.shutting_down ? 's' : '-';
    }
    for (uint64_t window : kWindows) {
      state += host.attached_windows_.Contains(window) ? 'a' : '-';
      const Profile* shown = HeldFor(window);
      state += shown ? static_cast<char>('0' + (shown - profiles)) : '-';
    }
    return state;
  }
};

int main() {
  std::vector<Step> steps = {{Action::kDetachAll}, {Action::kDelete, 0, 0}, {Action::kForget, 0, 0},
                             {Action::kForget, 0, 1}, {Action::kDie, 0, 1}, {Action::kQuit}};
  for (uint64_t window : kWindows) {
    steps.push_back({Action::kAttach, window});
    steps.push_back({Action::kDetach, window});
    for (int profile = 0; profile < 3; ++profile) {
      steps.push_back({Action::kShowThenCloseLastTab, window, profile});
    }
  }
  std::set<std::string> seen{World().State()};
  std::deque<std::vector<Step>> paths{{}};
  while (!paths.empty()) {
    const std::vector<Step> path = std::move(paths.front());
    paths.pop_front();
    for (const Step& step : steps) {
      World world;
      for (const Step& earlier : path) {
        world.Apply(earlier);
      }
      world.Apply(step);
      if (seen.insert(world.State()).second) {
        paths.push_back(path);
        paths.back().push_back(step);
      }
    }
  }
  std::puts("ok");
}
'''


class ShownProfileHoldTest(unittest.TestCase):
    def test_closing_a_windows_last_tab_leaves_its_profile_loaded(self):
        methods = '\n'.join(method(HOST, signature) for signature in (
            'base::DictValue ShowTab(const base::DictValue& args, uint64_t parent)',
            'void DetachWindow(uint64_t window_handle)',
            'void DetachAllWindows()',
            'void ForgetProfile(Profile* profile)',
            'void HoldShownProfile(uint64_t window, Profile* profile)',
            'void ReleaseShownProfile(const Profile* profile)') if signature in HOST)
        with tempfile.TemporaryDirectory() as folder:
            source = pathlib.Path(folder) / 'hold.cc'
            source.write_text(HARNESS.replace('@METHODS@', methods))
            self.assertEqual(compile_and_run(self, 'shown-profile-hold', [source]), 'ok\n')


if __name__ == '__main__':
    unittest.main()
