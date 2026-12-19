from pathlib import Path
import tempfile
import unittest
from support import LINUX, VALUES, between as body, compile_and_run, method

APP_HOST = LINUX / 'ac_linux_app_host.cc'


class AppHostAutoPictureInPictureTests(unittest.TestCase):
    def setUp(self):
        self.host = APP_HOST.read_text()

    def test_the_app_host_answers_whether_a_tab_is_shown_from_what_it_showed(self):
        shown = body(self.host, 'int AppTabShownForAutoPictureInPicture(', 'void AppTabLeftForAutoPictureInPicture(')
        self.assertIn('ShownByHost(contents)', shown)
        self.assertIn('return shown ? (*shown ? 1 : 0) : -1;', shown)
        self.assertEqual(self.host.count('g_ardia_linux_tab_shown = &AppTabShownForAutoPictureInPicture;'), 2)
        self.assertEqual(self.host.count('g_ardia_linux_tab_shown = nullptr;'), 2)

    def test_back_to_tab_requests_activation_only_for_the_live_source(self):
        self.assertIn('g_ardia_linux_pip_back_to_tab = &LinuxAppHost::BackToPipTab;', self.host)
        source = r'''
#include <cassert>
#include "base/values.h"
namespace content { struct WebContents {
  std::string id;
  const std::string& key() const { return id; }
}; }
struct AppTabObserver {
  static content::WebContents* FromWebContents(content::WebContents* tab) {
    return tab;
  }
};
struct LinuxAppHost;
LinuxAppHost& TheHost();
struct LinuxAppHost {
  content::WebContents* live = nullptr;
  int calls = 0;
  content::WebContents* FindTab(const std::string& key) {
    return key == "source" ? live : nullptr;
  }
  void Emit(std::string_view topic, base::DictValue payload) {
    assert(topic == "bridge");
    assert(*payload.FindString("event") == "activation");
    assert(*payload.FindString("key") == "source");
    assert(*payload.FindString("reason") == "pictureInPicture");
    ++calls;
  }
  BACK_TO_TAB
};
LinuxAppHost& TheHost() { static LinuxAppHost host; return host; }
int main() {
  content::WebContents source{"source"}, old{"source"}, released{""};
  TheHost().live = &source;
  assert(!LinuxAppHost::BackToPipTab(nullptr));
  assert(!LinuxAppHost::BackToPipTab(&old));
  assert(!LinuxAppHost::BackToPipTab(&released));
  assert(TheHost().calls == 0);
  assert(LinuxAppHost::BackToPipTab(&source));
  assert(TheHost().calls == 1);
}
'''
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'base').mkdir()
            (root / 'base/values.h').write_text(VALUES)
            handler = method(self.host, '  static bool BackToPipTab(')
            (root / 'main.cc').write_text(source.replace('BACK_TO_TAB', handler))
            compile_and_run(self, 'pip-return', [root / 'main.cc'], extra_includes=[root])

    def test_a_left_tab_tells_automatic_picture_in_picture_once_its_page_is_hidden(self):
        left = body(self.host, 'void AppTabLeftForAutoPictureInPicture(', 'void NoteAppTabLeftForAutoPictureInPicture(')
        self.assertIn('ShownByHost(contents.get()) != false', left)
        self.assertIn('helper->OnTabActivatedChanged(false);', left)
        note = body(self.host, 'void NoteAppTabLeftForAutoPictureInPicture(', 'void NoteAppTabReturnedForAutoPictureInPicture(')
        self.assertIn('DepartWhenLinuxPageHidden(', note)
        self.assertIn('&AppTabLeftForAutoPictureInPicture, contents->GetWeakPtr()', note)

    def test_returning_cancels_the_departure_and_closes_the_player_only_for_a_tab_that_was_left(self):
        returned = body(self.host, 'void NoteAppTabReturnedForAutoPictureInPicture(', 'using AppExtensionView')
        self.assertLess(returned.index('ReturnBeforeLinuxPageHidden(contents);'), returned.index('if (!was_left)'))
        self.assertLess(returned.index('if (!was_left)'), returned.index('helper->OnTabActivatedChanged(true);'))

    def test_hiding_or_replacing_the_shown_tab_leaves_it_and_showing_a_tab_returns_to_it(self):
        show = body(self.host, '  base::DictValue ShowTab(const base::DictValue& args, uint64_t parent) {', '  base::DictValue CloseTab(')
        hidden = body(show, 'if (!args.FindBool("visible").value_or(true)) {', 'return OkDict();')
        self.assertLess(hidden.index('HidePage(browser, found->second, false);'),
                        hidden.index('NoteAppTabLeftForAutoPictureInPicture(contents);'))
        self.assertLess(show.index('NoteShownTabLeft(browser, previous);'),
                        show.index('NoteAppTabLeftForAutoPictureInPicture(previous);'))
        self.assertLess(show.index('const bool was_left = ShownByHost(contents) == false;'),
                        show.index('NoteTabShownByHost(contents, true);'))
        self.assertIn('NoteAppTabReturnedForAutoPictureInPicture(contents, was_left);', show)

    def test_closing_or_detaching_a_window_never_opens_automatic_picture_in_picture(self):
        hide = body(self.host, '  void HidePage(Browser* browser, HostedBrowser& hosted, bool reparent_to_root) {', '  base::DictValue ShowTab(')
        self.assertNotIn('NoteAppTabLeftForAutoPictureInPicture', hide)
        left = body(self.host, '  void NoteShownTabLeft(Browser* browser, content::WebContents* shown) {', '  void HidePage(')
        self.assertNotIn('NoteAppTabLeftForAutoPictureInPicture', left)
        self.assertEqual(self.host.count('NoteAppTabLeftForAutoPictureInPicture('), 3)


if __name__ == '__main__':
    unittest.main()
