import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest

PATCHES = pathlib.Path(__file__).resolve().parents[2]
PATCH = PATCHES / 'chromium-fedcm-sign-in-prompt.patch'
COMPANION_PATCH = PATCHES / 'chromium-linux-companion-browsers.patch'

PROGRAM = r'''
#include <cassert>
#include <memory>
#include <vector>

namespace content { enum class Visibility { HIDDEN, OCCLUDED, VISIBLE }; }
namespace views {
struct Widget;
struct View {
  Widget* widget = nullptr;
  Widget* GetWidget() { return widget; }
};
template <class T> T* AsViewClass(T* view) { return view; }
}
namespace gfx {
struct Window { views::Widget* widget; };
using NativeWindow = Window*;
using NativeView = Window*;
}
struct views::Widget {
  static Widget* GetWidgetForNativeWindow(gfx::NativeWindow window) { return window->widget; }
  static Widget* GetWidgetForNativeView(gfx::NativeView view) { return view ? view->widget : nullptr; }
};
namespace web_modal {
struct WebContentsModalDialogHost {
  gfx::NativeView view;
  gfx::NativeView GetHostView() { return view; }
};
}
namespace base { template <class T> std::unique_ptr<T> WrapUnique(T* p) { return std::unique_ptr<T>(p); } }

struct AccountSelectionBubbleView : views::View {};
struct AccountSelectionBubbleDelegate {
  AccountSelectionBubbleDelegate(std::unique_ptr<AccountSelectionBubbleView>, views::View* view) : anchor_view(view) {}
  AccountSelectionBubbleDelegate* AsBubbleDialogDelegate() { return this; }
  void SetAnchorWidget(views::Widget* widget) { anchor_widget = widget; }
  views::View* anchor_view;
  views::Widget* anchor_widget = nullptr;
};
struct Tab;
struct Browser {
  views::Widget* primary;
  web_modal::WebContentsModalDialogHost dialogs;
  bool has_host = true;
  web_modal::WebContentsModalDialogHost* GetWebContentsModalDialogHostForTab(Tab*) { return has_host ? &dialogs : nullptr; }
};
struct BrowserElementsViews { static Browser* From(Browser* browser) { return browser; } };
struct Tab {
  Browser* browser;
  bool activated = true;
  bool modal_allowed = true;
  bool CanShowModalUI() { return modal_allowed; }
  bool IsActivated() { return activated; }
  Browser* GetBrowserWindowInterface() { return browser; }
};
struct Contents {
  gfx::NativeWindow window;
  content::Visibility visibility = content::Visibility::VISIBLE;
  gfx::NativeWindow GetTopLevelNativeWindow() { return window; }
  content::Visibility GetVisibility() { return visibility; }
};

struct FedCmAccountSelectionView {
  enum class DialogType { BUBBLE, MODAL };
  DialogType dialog_type_ = DialogType::BUBBLE;
  Tab* tab_;
  Contents* contents;
  views::View* anchor = nullptr;
  bool fits = true;
  bool popup_window_ = false;
  bool hide_dialog_widget_after_idp_login_popup_ = false;
  bool managed = false;
  std::vector<bool> rechecks;
  int updates = 0;
  std::unique_ptr<AccountSelectionBubbleView> parked_dialog_view_;
  std::unique_ptr<AccountSelectionBubbleDelegate> widget_delegate_;
  std::unique_ptr<views::Widget> dialog_widget_;

  Contents* web_contents() { return contents; }
  views::View* GetAnchorView() { return anchor; }
  bool CanFitInWebContents() { return fits; }
  bool IsDialogManaged(views::Widget*) { return managed; }
  void UpdateDialogVisibility(bool visible) { rechecks.push_back(visible); }
  void UpdateDialogVisibilityAndPosition() { ++updates; }
  void OnVisibilityChanged(content::Visibility visibility);

  AccountSelectionBubbleDelegate* Anchored() {
@ANCHOR@
    return widget_delegate_.get();
  }
  bool Shown() {
    bool should_show = true;
@SHOWN@
    return should_show;
  }
};
@VISIBILITY@

int main() {
  using content::Visibility;
  views::Widget shown_window, hidden_window;
  gfx::Window native{&shown_window}, unshown{&hidden_window};
  Browser browser{&shown_window, {&native}}, companion{&hidden_window, {&native}};
  Tab tab{&browser};
  Contents contents{&native};
  FedCmAccountSelectionView prompt{.tab_ = &tab, .contents = &contents};

  for (auto visibility : {Visibility::HIDDEN, Visibility::OCCLUDED, Visibility::VISIBLE}) {
    contents.visibility = visibility;
    for (unsigned state = 0; state < 16; ++state) {
      prompt.fits = !(state & 1);
      prompt.popup_window_ = state & 2;
      prompt.hide_dialog_widget_after_idp_login_popup_ = state & 4;
      tab.modal_allowed = !(state & 8);
      assert(prompt.Shown() == (state == 0 && visibility != Visibility::HIDDEN));
    }
  }
  prompt.parked_dialog_view_ = std::make_unique<AccountSelectionBubbleView>();
  prompt.tab_ = nullptr;
  assert(!prompt.Anchored());
  prompt.tab_ = &tab;
  tab.browser = nullptr;
  assert(!prompt.Anchored());
  tab.browser = &browser;
  browser.has_host = false;
  assert(!prompt.Anchored());
  browser.has_host = true;
  browser.dialogs.view = nullptr;
  assert(!prompt.Anchored());
  browser.dialogs.view = &native;
  native.widget = nullptr;
  assert(!prompt.Anchored());
  native.widget = &shown_window;
  assert(prompt.parked_dialog_view_);

  assert(prompt.Anchored()->anchor_widget == &shown_window);
  contents.window = nullptr;
  assert(prompt.Anchored()->anchor_widget == &shown_window);
  contents.window = &native;
  views::View anchor{&hidden_window};
  prompt.anchor = &anchor;
  tab.browser = &companion;
  contents.window = nullptr;
  assert(!prompt.Anchored()->anchor_view && prompt.Anchored()->anchor_widget == &shown_window);
  contents.window = &unshown;
  assert(!prompt.Anchored()->anchor_view && prompt.Anchored()->anchor_widget == &shown_window);
  anchor.widget = &shown_window;
  assert(prompt.Anchored()->anchor_view == &anchor && !prompt.Anchored()->anchor_widget);

  for (auto visibility : {Visibility::HIDDEN, Visibility::OCCLUDED, Visibility::VISIBLE}) {
    for (unsigned state = 0; state < 64; ++state) {
      prompt.rechecks.clear();
      prompt.updates = 0;
      prompt.tab_ = state & 1 ? &tab : nullptr;
      prompt.dialog_type_ = state & 2 ? FedCmAccountSelectionView::DialogType::BUBBLE
                                      : FedCmAccountSelectionView::DialogType::MODAL;
      prompt.dialog_widget_ = state & 4 ? std::make_unique<views::Widget>() : nullptr;
      prompt.managed = state & 8;
      tab.activated = state & 16;
      tab.modal_allowed = state & 32;
      prompt.OnVisibilityChanged(visibility);
      bool bubble = (state & 3) == 3;
      bool managed = (state & 12) == 12;
      bool retry = (state & 48) == 48 && visibility != Visibility::HIDDEN;
      assert(prompt.updates == (bubble && !managed && retry));
      assert(prompt.rechecks == std::vector<bool>(bubble && managed, true));
    }
  }
}
'''

FOREGROUND = r'''
#include <cassert>

namespace views { struct Widget {}; }
struct BrowserWindowInterface {
  views::Widget* widget;
  BrowserWindowInterface* owner = nullptr;
};
struct BrowserElementsViews {
  BrowserWindowInterface* browser;
  static BrowserElementsViews* From(BrowserWindowInterface* browser) {
    if (!browser->widget) return nullptr;
    static BrowserElementsViews elements;
    elements.browser = browser;
    return &elements;
  }
  views::Widget* GetPrimaryWindowWidget() { return browser->widget; }
};
BrowserWindowInterface* Owner(const BrowserWindowInterface* browser) { return browser->owner; }
bool Companion(const BrowserWindowInterface* browser) { return browser->owner; }
[[maybe_unused]] BrowserWindowInterface* (*g_ardia_linux_companion_owner)(const BrowserWindowInterface*) = &Owner;
[[maybe_unused]] bool (*g_ardia_linux_is_companion)(const BrowserWindowInterface*) = &Companion;

struct Dialog {
  views::Widget* held_by;
  views::Widget* parent() { return held_by; }
  void Reparent(views::Widget* parent) { held_by = parent; }
};
struct Tab {
  BrowserWindowInterface* browser;
  BrowserWindowInterface* GetBrowserWindowInterface() { return browser; }
};
struct TabDialogManager {
  Tab* tab_interface_;
  Dialog* widget_;
  views::Widget* GetHostWidget() { return tab_interface_->browser->widget; }
  void UpdateDialogVisibility() {}
  void TabDidEnterForeground() {
@REPARENT@
  }
};

int main() {
  views::Widget first, second, unshown_first, unshown_second;
  BrowserWindowInterface a{&first}, b{&second};
  BrowserWindowInterface companion_a{&unshown_first, &a}, companion_b{&unshown_second, &b};
  Tab tab{&companion_a};
  Dialog dialog{&first};
  TabDialogManager manager{&tab, &dialog};
  manager.TabDidEnterForeground();
  assert(dialog.parent() == &first);
  tab.browser = &companion_b;
  manager.TabDidEnterForeground();
  assert(dialog.parent() == &second);
  b.widget = nullptr;
  manager.TabDidEnterForeground();
  assert(dialog.parent() == &second);
  tab.browser = &a;
  manager.TabDidEnterForeground();
  assert(dialog.parent() == &first);
}
'''


def patched(marker, patch=PATCH):
    hunk, = (part for part in re.split(r'\n(?:@@ |--- )', patch.read_text()) if marker in part)
    return '\n'.join(line[1:] for line in hunk.splitlines()[1:] if line[:1] in (' ', '+'))


def run(case, program):
    with tempfile.TemporaryDirectory(prefix='ardia-fedcm-') as directory:
        source = pathlib.Path(directory) / 'prompt.cc'
        binary = pathlib.Path(directory) / 'prompt'
        source.write_text(program)
        subprocess.run(['clang++', '-std=c++20', str(source), '-o', str(binary)], check=True)
        ran = subprocess.run([str(binary)], capture_output=True, text=True, timeout=30)
    case.assertEqual(ran.returncode, 0, ran.stderr)


class FedCmSignInPromptTests(unittest.TestCase):
    def test_the_series_undoes_the_helium_patch_that_hides_the_passive_prompt(self):
        steps = (PATCHES / 'series').read_text().splitlines()
        self.assertTrue(f'chromium {PATCH.name}' in steps, 'the passive sign-in prompt is never shown')

    def test_both_widget_creation_paths_wait_for_a_host_before_observing(self):
        created = re.findall(r'^[ +] +dialog_widget_ = CreateDialogWidget\(\);\n'
                             r'\+ +if \(!dialog_widget_\) \{\n\+ +return;\n\+ +\}\n'
                             r'  +dialog_widget_observation_\.Observe', PATCH.read_text(), re.M)
        self.assertEqual(len(created), 2)
        self.assertIn('+  if (!GetDialogWidget() && !parked_dialog_view_) {', PATCH.read_text())

    @unittest.skipUnless(shutil.which('clang++'), 'requires clang++')
    def test_the_passive_prompt_shows_in_the_window_that_shows_its_tabs_dialogs(self):
        anchor = patched('AccountSelectionBubbleDelegate>(')
        shown = patched('!CanFitInWebContents()')
        visibility = patched('::OnVisibilityChanged(\n')
        bubble = 'DialogType::BUBBLE) {\n'
        program = (PROGRAM
                   .replace('@ANCHOR@', anchor[anchor.index(bubble) + len(bubble):anchor.index('dialog_widget =')])
                   .replace('@SHOWN@', shown[shown.index('if (dialog_type_'):shown.rindex('\n}')])
                   .replace('@VISIBILITY@', visibility[visibility.index('void FedCm'):visibility.index('\n}\n', visibility.index('::OnVisibilityChanged(')) + 3]))
        run(self, program)

    @unittest.skipUnless(shutil.which('clang++'), 'requires clang++')
    def test_a_companion_tabs_dialog_follows_it_to_the_window_that_shows_it(self):
        hunk = patched('auto* parent_widget = GetHostWidget();', COMPANION_PATCH)
        run(self, FOREGROUND.replace('@REPARENT@', hunk[hunk.index('auto* parent_widget'):]))


if __name__ == '__main__':
    unittest.main()
