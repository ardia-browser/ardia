import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

TESTS = Path(__file__).resolve().parent
APPLY = TESTS.parent / 'apply.sh'
MANAGER = 'chrome/browser/ui/tabs/tab_dialog_manager.cc'
CREATE = '''  views::Widget* host = GetHostWidget();
  CHECK(host);

  if (base::FeatureList::IsEnabled(features::kTabModalUsesDesktopWidget)) {
    delegate->set_use_desktop_widget_override(true);
  }

  return base::WrapUnique(views::DialogDelegate::CreateDialogWidget(
      delegate, gfx::NativeWindow(), host->GetNativeView()));
'''
CHROMIUM = '''#include "chrome/browser/ui/tabs/public/tab_dialog_manager.h"

views::Widget* TabDialogManager::CreateTabScopedDialog(
    views::DialogDelegate* delegate) {
''' + CREATE + '''}

bool TabDialogManager::GetDialogWidgetVisibility() {
  return GetWidgetVisibility(tab_interface_->IsVisible(), is_minimized,
                             params_->should_show_callback);
}

void TabDialogManager::TabWillEnterBackground(TabInterface* tab_interface) {
  if (widget_) {
  }
}
'''


def hook_manager(tree):
    layer = APPLY.read_text()
    library = layer[layer.index("read -r -d '' hooklib"):layer.index('if [[ $mode == check ]]; then\n  diff')]
    block = re.search(r'hook "\$src/' + re.escape(MANAGER) + r'" .*?\nPY\n', layer, re.S).group()
    for mode in ('apply', 'check'):
        script = f'set -euo pipefail\nmode={mode}\ndrift=0\nsrc=$1\n{library}\n{block}\nexit $drift\n'
        subprocess.run(['bash', '-c', script, 'bash', tree], check=True, capture_output=True, text=True)
    return (Path(tree) / MANAGER).read_text()


class TabDialogParentTests(unittest.TestCase):
    def test_a_tab_dialog_opens_at_the_level_its_window_has_now(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / MANAGER
            path.parent.mkdir(parents=True)
            path.write_text(CHROMIUM)
            hooked = hook_manager(directory)
            create = re.search(r'TabDialogManager::CreateTabScopedDialog\(\n.*?\n\}\n', hooked, re.S).group()
            (Path(directory) / 'create_tab_scoped_dialog.inc').write_text('views::Widget* ' + create)
            binary = Path(directory) / 'tab-dialog-parent'
            subprocess.run([
                os.environ.get('CXX', 'c++'), '-std=c++20', '-Wall', '-Wextra', '-Werror',
                '-I', directory, TESTS / 'tab_dialog_parent_test.cc', '-o', binary,
            ], check=True)
            subprocess.run([binary], check=True)
