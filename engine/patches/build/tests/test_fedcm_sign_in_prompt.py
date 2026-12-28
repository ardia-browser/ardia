import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest

PATCHES = pathlib.Path(__file__).resolve().parents[2]
PATCH = PATCHES / 'chromium-fedcm-sign-in-prompt.patch'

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
}
struct views::Widget {
  static Widget* GetWidgetForNativeWindow(gfx::NativeWindow window) { return window->widget; }
};
namespace base { template <class T> std::unique_ptr<T> WrapUnique(T* p) { return std::unique_ptr<T>(p); } }

struct AccountSelectionBubbleView : views::View {};
struct AccountSelectionBubbleDelegate {
  AccountSelectionBubbleDelegate(std::unique_ptr<AccountSelectionBubbleView>, views::View* view) : anchor_view(view) {}
  AccountSelectionBubbleDelegate* AsBubbleDialogDelegate() { return this; }
  void SetAnchorWidget(views::Widget* widget) { anchor_widget = widget; }
  views::View* anchor_view;
  views::Widget* anchor_widget = nullptr;
};
struct Browser {
  views::Widget* primary;
  views::Widget* GetPrimaryWindowWidget() { return primary; }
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

  AccountSelectionBubbleDelegate& Anchored() {
@ANCHOR@
    return *widget_delegate_;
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
  gfx::Window native{&shown_window};
  Browser browser{&shown_window}, companion{&hidden_window};
  Tab tab{&browser};
  Contents contents{&native};
  FedCmAccountSelectionView prompt{.tab_ = &tab, .contents = &contents};

  assert(prompt.Shown());
  for (bool* hides : {&prompt.popup_window_, &prompt.hide_dialog_widget_after_idp_login_popup_}) {
    *hides = true;
    assert(!prompt.Shown());
    *hides = false;
  }
  for (bool* needed : {&prompt.fits, &tab.modal_allowed}) {
    *needed = false;
    assert(!prompt.Shown());
    *needed = true;
  }
  contents.visibility = Visibility::HIDDEN;
  assert(!prompt.Shown());
  contents.visibility = Visibility::OCCLUDED;
  assert(prompt.Shown());

  assert(prompt.Anchored().anchor_widget == &shown_window);
  contents.window = nullptr;
  assert(prompt.Anchored().anchor_widget == &shown_window);
  contents.window = &native;
  views::View anchor{&hidden_window};
  prompt.anchor = &anchor;
  tab.browser = &companion;
  assert(!prompt.Anchored().anchor_view && prompt.Anchored().anchor_widget == &shown_window);
  anchor.widget = &shown_window;
  assert(prompt.Anchored().anchor_view == &anchor && !prompt.Anchored().anchor_widget);

  prompt.OnVisibilityChanged(Visibility::HIDDEN);
  assert(prompt.updates == 0);
  prompt.OnVisibilityChanged(Visibility::VISIBLE);
  assert(prompt.updates == 1);
  tab.modal_allowed = false;
  prompt.OnVisibilityChanged(Visibility::VISIBLE);
  assert(prompt.updates == 1);
  tab.modal_allowed = true;
  tab.activated = false;
  prompt.OnVisibilityChanged(Visibility::VISIBLE);
  assert(prompt.updates == 1);
  prompt.dialog_widget_ = std::make_unique<views::Widget>();
  prompt.managed = true;
  prompt.OnVisibilityChanged(Visibility::HIDDEN);
  prompt.OnVisibilityChanged(Visibility::VISIBLE);
  assert((prompt.rechecks == std::vector<bool>{true, true}) && prompt.updates == 1);
}
'''


def patched(marker):
    hunk, = (part for part in re.split(r'\n(?:@@ |--- )', PATCH.read_text()) if marker in part)
    return '\n'.join(line[1:] for line in hunk.splitlines()[1:] if line[:1] in (' ', '+'))


class FedCmSignInPromptTests(unittest.TestCase):
    def test_the_series_undoes_the_helium_patch_that_hides_the_passive_prompt(self):
        steps = (PATCHES / 'series').read_text().splitlines()
        self.assertTrue(f'chromium {PATCH.name}' in steps, 'the passive sign-in prompt is never shown')

    @unittest.skipUnless(shutil.which('clang++'), 'requires clang++')
    def test_the_passive_prompt_shows_in_the_window_that_holds_its_page(self):
        anchor = patched('const gfx::NativeWindow page_window')
        shown = patched('!CanFitInWebContents()')
        visibility = patched('::OnVisibilityChanged(\n')
        program = (PROGRAM
                   .replace('@ANCHOR@', anchor[anchor.index('const gfx::NativeWindow'):anchor.index('dialog_widget =')])
                   .replace('@SHOWN@', shown[shown.index('if (dialog_type_'):shown.rindex('\n}')])
                   .replace('@VISIBILITY@', visibility[visibility.index('void FedCm'):visibility.index('\n}\n', visibility.index('::OnVisibilityChanged(')) + 3]))
        with tempfile.TemporaryDirectory(prefix='ardia-fedcm-') as directory:
            source = pathlib.Path(directory) / 'prompt.cc'
            binary = pathlib.Path(directory) / 'prompt'
            source.write_text(program)
            subprocess.run(['clang++', '-std=c++20', str(source), '-o', str(binary)], check=True)
            ran = subprocess.run([str(binary)], capture_output=True, text=True, timeout=30)
        self.assertEqual(ran.returncode, 0, ran.stderr)


if __name__ == '__main__':
    unittest.main()
