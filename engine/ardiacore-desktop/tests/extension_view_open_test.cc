#include "ardia/desktop/ac_desktop_extension_view_policy.h"

#include <algorithm>
#include <cassert>
#include <functional>
#include <map>
#include <memory>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

namespace base {
using OnceClosure = std::function<void()>;
template <class F, class... Args>
std::function<void()> BindOnce(F function, Args... args) {
  return [=] { std::invoke(function, args...); };
}
template <class F, class... Args>
std::function<void()> BindRepeating(F, Args...) { return [] {}; }
struct ScopedClosureRunner {
  explicit ScopedClosureRunner(std::function<void()> run) : run(std::move(run)) {}
  ~ScopedClosureRunner() { if (run) run(); }
  std::function<void()> Release() { return std::exchange(run, nullptr); }
  std::function<void()> run;
};
struct Value {};
struct DictValue {
  DictValue Set(const char*, Value) { return *this; }
  operator Value() const { return {}; }
};
}

struct GURL {
  bool SchemeIs(const char*) const { return true; }
  std::string host() const { return "alpha"; }
};
struct Profile {
  bool incognito = false;
  bool IsOffTheRecord() const { return incognito; }
};
struct Browser {
  Profile* profile;
  Profile* GetProfile() const { return profile; }
  bool IsDeleteScheduled() const { return false; }
};
using BrowserWindowInterface = Browser;

bool extension_enabled = true;
bool host_made = true;

namespace extensions {
constexpr char kExtensionScheme[] = "chrome-extension";
struct ExtensionHost {};
struct ExtensionViewHost : ExtensionHost { void CreateRendererSoon() {} };
struct Extension { std::string id() const { return "alpha"; } };
struct ExtensionRegistry {
  static ExtensionRegistry* Get(Profile*) { static ExtensionRegistry all; return &all; }
  const ExtensionRegistry& enabled_extensions() const { return *this; }
  const Extension* GetByID(const std::string&) const {
    static const Extension alpha;
    return extension_enabled ? &alpha : nullptr;
  }
};
namespace util {
bool IsIncognitoEnabled(const std::string&, Profile*) { return false; }
}
struct ExtensionViewHostFactory {
  template <class... Args>
  static std::unique_ptr<ExtensionViewHost> CreatePopupHost(const Args&...) {
    return host_made ? std::make_unique<ExtensionViewHost>() : nullptr;
  }
  template <class... Args>
  static std::unique_ptr<ExtensionViewHost> CreateSidePanelHost(const Args&...) {
    return nullptr;
  }
};
}

std::vector<std::string> heard;

namespace ardia::desktop {
struct ShowPopupCallback : std::function<void(extensions::ExtensionHost*)> {
  using function::function;
  void Run(extensions::ExtensionHost* shown) const { (*this)(shown); }
};
using Resized = std::function<void()>;
enum class DesktopExtensionViewKind { kPopup, kSidePanel };
struct DesktopExtensionViewOptions {
  int configure_params = 0;
  int before_widget_close = 0;
  int popup_request = 0;
};

ExtensionPopupRequests<ShowPopupCallback>& Requests() {
  static ExtensionPopupRequests<ShowPopupCallback> requests;
  return requests;
}
std::unique_ptr<int>& Wait() { static std::unique_ptr<int> wait; return wait; }
uint64_t g_window_of(const Browser*) { return 1; }
void CloseExtensionPopupIfTabMoves(int, std::function<void()>) {}

@@REQUESTS@@

struct DesktopExtensionView {
  static std::unique_ptr<DesktopExtensionView> Open(
      Browser*, const GURL&, DesktopExtensionViewKind, Resized,
      std::function<void()>, DesktopExtensionViewOptions);
  template <class... Args>
  explicit DesktopExtensionView(std::unique_ptr<extensions::ExtensionViewHost> host, Args...)
      : host_(std::move(host)) {}
  ~DesktopExtensionView() { AnswerExtensionPopup(popup_request_, nullptr); }
  void BuildWidget(int) {}
  void CloseSoon() {}
  DesktopExtensionView* GetWeakPtr() { return this; }
  std::unique_ptr<extensions::ExtensionViewHost> host_;
  int popup_request_ = 0;
  DesktopExtensionView& weak_factory_ = *this;
};

@@OPEN@@
}

using AppExtensionView = ardia::desktop::DesktopExtensionView;
using AppExtensionViewKind = ardia::desktop::DesktopExtensionViewKind;

struct Host;
using LinuxAppHost = Host;
struct Host {
  struct Slot { uint64_t parent; std::string shown; };
  struct Reply {
    void SendDict(base::DictValue) { heard.push_back("no tab"); }
    void Run(base::Value) { heard.push_back("no tab"); }
  };
  void ExtensionViewResized() {}
  void ExtensionViewClosed(const std::string&) {}
  Host* GetWeakPtr() { return this; }
  static bool IsRunningOnWayland() { return false; }
  Browser* Find(const std::string&) { return &browser; }
  Browser* FindTab(const std::string&) { return &browser; }
  Browser* BrowserOf(Browser* found) { return found; }

  void OpenOnLinux(int popup_request, Reply reply) {
    const uint64_t window_handle = 1;
@@LINUX@@
    kept = std::move(view);
  }
  void OpenOnWindows(int popup_request, Reply reply) {
    const uint64_t parent = 1;
@@WINDOWS@@
    kept = std::move(view);
  }

  Profile owner;
  Profile* profile = &owner;
  Browser browser{&owner};
  Browser elsewhere{&owner};
  std::map<Browser*, Slot> hosted_{{&browser, {1, "tab"}}};
  std::map<uint64_t, Browser*> extension_view_browsers_;
  Host& weak_factory_ = *this;
  const std::string key = "popup";
  const std::string source = "tab";
  const GURL url{};
  const AppExtensionViewKind kind = AppExtensionViewKind::kPopup;
  std::unique_ptr<AppExtensionView> kept;
};

enum Exit { kNoBrowser, kExtensionOff, kNotInIncognito, kNoHost, kOtherBrowser, kNone };
enum Event { kFailed, kTimedOut, kNewerCall, kShown };

int Call(Browser* browser, const std::string& name) {
  ardia::desktop::ShowPopupCallback replaced;
  ardia::desktop::ShowPopupCallback answer = [name](extensions::ExtensionHost* shown) {
    heard.push_back(name + (shown ? " shown" : " failed"));
  };
  const int request =
      *ardia::desktop::Requests().Begin("tab", browser, 1, "alpha", answer, replaced);
  if (replaced) replaced(nullptr);
  return request;
}

void Open(Host& host, bool windows, Exit exit, int request) {
  host.hosted_.at(&host.browser).shown = exit == kNoBrowser ? "other" : "tab";
  host.owner.incognito = exit == kNotInIncognito;
  extension_enabled = exit != kExtensionOff;
  host_made = exit != kNoHost;
  windows ? host.OpenOnWindows(request, {}) : host.OpenOnLinux(request, {});
}

void TestEveryOrder(bool windows, Exit exit) {
  using ardia::desktop::AnswerExtensionPopup;
  std::vector<Event> order{kFailed, kTimedOut, kNewerCall, kShown};
  extensions::ExtensionHost shown;
  do {
    heard.clear();
    Host host;
    const int first = Call(exit == kOtherBrowser ? &host.elsewhere : &host.browser, "first");
    int newer = 0;
    for (Event event : order) {
      if (event == kFailed) {
        Open(host, windows, exit, first);
        assert(!host.kept && heard.back() == "no tab");
      } else if (event == kNewerCall) {
        newer = Call(&host.browser, "newer");
      } else {
        AnswerExtensionPopup(first, event == kShown ? &shown : nullptr);
      }
      assert(heard.front() == (order.front() == kShown ? "first shown" : "first failed"));
      assert(ardia::desktop::Requests().current() == newer);
    }
    assert(heard.size() == 2);
    Open(host, windows, kNone, newer);
    assert(host.kept && heard.size() == 2);
    AnswerExtensionPopup(newer, &shown);
    host.kept.reset();
    assert(heard.size() == 3 && heard.back() == "newer shown");
  } while (std::next_permutation(order.begin(), order.end()));
}

int main() {
  for (bool windows : {false, true}) {
    for (Exit exit : {kNoBrowser, kExtensionOff, kNotInIncognito, kNoHost, kOtherBrowser}) {
      TestEveryOrder(windows, exit);
    }
  }
}
