import pathlib
import tempfile
import unittest

from support import LINUX, VALUES, compile_and_run, method


HARNESS = r'''
#include <cassert>
#include <map>
#include <string>
#include "base/values.h"

struct AppTabObserver;
namespace content {
struct WebContents {
  AppTabObserver* observer;
  bool host_visibility = true;
};
}
struct AppTabObserver {
  std::string id;
  static AppTabObserver* FromWebContents(content::WebContents* page) { return page->observer; }
  static int TabIdOf(content::WebContents*) { return 7; }
  const std::string& key() const { return id; }
  void ReleaseKey() { id.clear(); }
};
void ForgetTabShownByHost(content::WebContents* page) { page->host_visibility = false; }

struct Host {
  struct Hosted { std::string owner_key, shown; };
  struct Core {
    content::WebContents* page = nullptr;
    bool offered = true;
    void TabDestroyed(AppTabObserver* observer) {
      assert(page && observer == page->observer && observer->key() == "page");
      page = nullptr;
    }
    void EraseOffer(int id) { assert(id == 7); offered = false; }
  } core_;
  std::map<int, Hosted> hosted_{{1, {"page", "page"}}, {2, {"other", "other"}}};
  int events = 0;
  content::WebContents* FindTab(const std::string& key) {
    return key == "page" ? core_.page : nullptr;
  }
  void HidePage(int source, Hosted& hosted, bool reparent) {
    assert(source == 1 && !reparent && !FindTab(hosted.shown));
    hosted.shown.clear();
  }
  void Emit(std::string_view topic, base::DictValue payload) {
    assert(topic == "tab" && *payload.FindString("name") == "windowClose");
    assert(*payload.FindString("key") == "page" && !FindTab("page"));
    assert(hosted_[1].shown.empty() && hosted_[1].owner_key.empty());
    ++events;
  }
  RELEASE_TAB
};

int main() {
  Host host;
  AppTabObserver observer{"page"}, stale{"page"};
  content::WebContents page{&observer}, replacement{&stale}, standalone{nullptr};
  host.core_.page = &page;
  host.ReleaseTabToApp(&standalone);
  host.ReleaseTabToApp(&replacement);
  assert(host.events == 0 && host.core_.page == &page);
  host.ReleaseTabToApp(&page);
  host.ReleaseTabToApp(&page);
  assert(host.events == 1 && observer.key().empty() && !host.core_.offered);
  assert(!page.host_visibility && replacement.host_visibility);
  assert(host.hosted_[2].shown == "other" && host.hosted_[2].owner_key == "other");
}
'''


class WebAppTests(unittest.TestCase):
    def test_only_the_transferred_tab_releases_its_host_binding_once(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        release = method(host, '  void ReleaseTabToApp(')
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            (root / 'base').mkdir()
            (root / 'base/values.h').write_text(VALUES)
            (root / 'main.cc').write_text(HARNESS.replace('RELEASE_TAB', release))
            compile_and_run(self, 'transfer', [root / 'main.cc'], extra_includes=[root])
