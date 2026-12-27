#include <iostream>
#include <optional>

#include "../../ardiacore-desktop/tests/extension_view_stand_ins.h"

#define FROM_HERE 0
#define LOG(level) std::ostream(nullptr)

std::vector<std::function<void()>> posted;
std::function<void()> time_out;

struct BrowserCollectionObserver {
  virtual ~BrowserCollectionObserver() = default;
  virtual void OnBrowserClosed(BrowserWindowInterface* browser) = 0;
};
struct GlobalBrowserCollection {
  static GlobalBrowserCollection* GetInstance() { return nullptr; }
};

namespace base {
template <class T>
struct NoDestructor {
  T& operator*() { return value; }
  T value;
};
template <class T>
struct WeakPtr {
  explicit operator bool() const { return owner; }
  T* get() const { return owner; }
  T* owner;
};
template <class T>
struct WeakPtrFactory {
  explicit WeakPtrFactory(T* owner) : owner(owner) {}
  WeakPtr<T> GetWeakPtr() { return {owner}; }
  T* owner;
};
template <class, class Observer>
struct ScopedObservation {
  explicit ScopedObservation(Observer*) {}
  void Observe(GlobalBrowserCollection*) {}
};
int Seconds(int seconds) { return seconds; }
struct OneShotTimer {
  ~OneShotTimer() { time_out = nullptr; }
  void Start(int, int seconds, std::function<void()> run) {
    assert(seconds == 10);
    time_out = std::move(run);
  }
};
struct SingleThreadTaskRunner {
  static SingleThreadTaskRunner* GetCurrentDefault() { static SingleThreadTaskRunner all; return &all; }
  void PostTask(int, std::function<void()> run) { posted.push_back(std::move(run)); }
};
}

namespace ardiacore {
enum class ExtensionViewKind { kPopup, kSidePanel };
struct WindowHost {
  static WindowHost* ForBrowser(Browser*) { static WindowHost host; return &host; }
  bool internal() const { return false; }
};
struct TabBridge { static void GetOrCreate(content::WebContents*) {} };
bool HostExtensionActionPopup(content::WebContents*, const std::string&) { return true; }

namespace {
struct HostedView {
  HostedView(std::unique_ptr<extensions::ExtensionViewHost> host, Browser*, ExtensionViewKind)
      : host(std::move(host)) {}
  content::WebContents* contents() { return &page; }
  void set_shown_callback(ShowPopupCallback callback) { callback.Run(host.get()); }
  void Start() {}
  std::unique_ptr<extensions::ExtensionViewHost> host;
  content::WebContents page;
};
std::map<content::WebContents*, std::unique_ptr<HostedView>>& Views() {
  static std::map<content::WebContents*, std::unique_ptr<HostedView>> views;
  return views;
}

@@POPUPS@@
}

using ardiacore::ExtensionViewKind;
enum Exit { kClosing, kNoTab, kNotAnExtension, kExtensionOff, kNotInIncognito, kNoHost, kNone };
enum Event { kFailed, kTimedOut, kNewerCall };
constexpr Exit kExits[] = {kClosing, kNoTab, kNotAnExtension, kExtensionOff, kNotInIncognito, kNoHost};

void Call(Browser& browser, const std::string& extension) {
  std::string error;
  ShowPopupCallback answer = Hear(extension);
  assert(ardiacore::OpenActionPopup(browser, {extension}, answer, &error) == true);
}

bool Open(Browser* browser, Exit exit, ExtensionViewKind kind = ExtensionViewKind::kPopup) {
  if (browser) {
    browser->closing = exit == kClosing;
    browser->has_tab = exit != kNoTab;
    browser->profile->incognito = exit == kNotInIncognito;
  }
  extension_enabled = exit != kExtensionOff;
  host_made = exit != kNoHost;
  const bool opened = ardiacore::OpenExtensionView(browser, GURL{exit != kNotAnExtension}, kind);
  if (browser) browser->has_tab = true;
  return opened;
}

void Reset() {
  ardiacore::Pending().reset();
  heard.clear();
}

int main() {
  using Heard = std::vector<std::string>;
  Profile profile;
  Browser window{&profile};
  Browser other{&profile};
  for (Exit exit : kExits) {
    std::vector<Event> order{kFailed, kTimedOut, kNewerCall};
    do {
      Reset();
      Call(window, "alpha");
      for (Event event : order) {
        if (event == kFailed) {
          assert(!Open(&window, exit));
        } else if (event == kNewerCall) {
          Call(window, "beta");
        } else if (time_out && ardiacore::Pending()->extension_id() == "alpha") {
          const auto run = time_out;
          run();
        }
        assert(heard == Heard{"alpha failed"});
      }
      assert(ardiacore::Pending()->extension_id() == "beta");
    } while (std::next_permutation(order.begin(), order.end()));

    Reset();
    Call(other, "alpha");
    assert(!Open(&window, exit) && heard.empty() && ardiacore::Pending());

    Reset();
    Call(window, "alpha");
    assert(!Open(&window, exit, ExtensionViewKind::kSidePanel) && heard.empty() && ardiacore::Pending());
    assert(!Open(nullptr, exit) && heard.empty() && ardiacore::Pending());
    ardiacore::Pending()->OnBrowserClosed(&window);
    std::exchange(posted, {}).front()();
    assert(heard == Heard{"alpha failed"} && !ardiacore::Pending());

    assert(!Open(&window, exit) && heard.size() == 1);
  }
  Reset();
  Call(window, "alpha");
  assert(Open(&window, kNone) && heard == Heard{"alpha shown"} && !ardiacore::Pending());
  ardiacore::Views().clear();
}
