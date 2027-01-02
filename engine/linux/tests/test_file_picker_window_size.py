import pathlib
import shutil
import subprocess
import tempfile
import unittest
from support import LINUX, REPO, between, compile_and_run, inline_body

PATCHES = REPO / 'engine/patches'
PATCH = PATCHES / 'chromium-linux-file-picker-window-size.patch'
DELEGATE = 'chrome/browser/ui/browser_web_contents_delegate/browser_web_contents_delegate.cc'
CHROMIUM_DELEGATE = '''  return web_contents;
}

std::optional<gfx::Rect> BrowserWebContentsDelegate::GetWindowBoundsInScreen() {
  // Note that `GetBounds` here returns the screen coordinate bounds
  // from the browser widget. This is not to be confused with
  // `views::View::bounds()` which returns parent-relative bounds.
  return window_->GetBounds();
}

bool BrowserWebContentsDelegate::IsWebContentsCreationOverridden(
'''
PROGRAM = r'''
#include <cassert>
#include <cstdint>
#include <cstdio>
#include <functional>
#include <map>
#include <optional>
namespace gfx {
struct Size {
  int w = 0, h = 0;
  bool IsEmpty() const { return w <= 0 || h <= 0; }
};
struct Rect {
  int x = 0, y = 0;
  Size s;
  Size size() const { return s; }
  void set_size(Size size) { s = size; }
};
}
struct BrowserWindowInterface {};
struct BrowserWindow {
  gfx::Rect page;
  gfx::Rect GetBounds() const { return page; }
};
struct BrowserWebContentsDelegate {
  BrowserWindow* window_;
  std::reference_wrapper<BrowserWindowInterface> browser_;
  std::optional<gfx::Rect> GetWindowBoundsInScreen();
};
DELEGATE_CODE
struct ExtensionWindows {
  std::map<uint64_t, gfx::Rect> windows;
  gfx::Rect BoundsOf(uint64_t app_window) const {
    auto found = windows.find(app_window);
    return found == windows.end() ? gfx::Rect() : found->second;
  }
};
struct LinuxAppHost {
  uint64_t parent = 0;
  ExtensionWindows extension_windows_;
  uint64_t ParentOfBrowser(const BrowserWindowInterface*) const { return parent; }
HOST_CODE
} host;
LinuxAppHost& TheHost() { return host; }
int main() {
  BrowserWindowInterface browser;
  BrowserWindow window{{250, 60, {361, 641}}};
  BrowserWebContentsDelegate delegate{&window, browser};
  auto refused = [&] {
    const gfx::Size size = delegate.GetWindowBoundsInScreen()->size();
    return size.w < 400 || size.h < 300;
  };
  assert(refused());
INSTALL_CODE
  assert(refused());
  host.parent = 7;
  assert(refused());
  host.extension_windows_.windows[7] = {40, 40, {560, 700}};
  assert(!refused());
  assert(delegate.GetWindowBoundsInScreen()->x == 250);
  window.page.s = {801, 281};
  host.extension_windows_.windows[7].s = {1000, 340};
  assert(!refused());
  window.page.s = {211, 201};
  host.extension_windows_.windows[7].s = {380, 260};
  assert(refused());
  host.extension_windows_.windows[7].s = {399, 900};
  assert(refused());
  host.extension_windows_.windows[7].s = {900, 299};
  assert(refused());
  std::puts("ok");
}
'''


class FilePickerWindowSizeTests(unittest.TestCase):
    def test_a_small_page_in_a_big_window_may_pick_a_file_and_a_small_window_may_not(self):
        if shutil.which('git') is None:
            self.skipTest('git is unavailable')
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        with tempfile.TemporaryDirectory(prefix='ardia-file-picker-') as directory:
            target = pathlib.Path(directory) / DELEGATE
            target.parent.mkdir(parents=True)
            target.write_text(CHROMIUM_DELEGATE)
            applied = subprocess.run(['git', 'apply', '--whitespace=nowarn', str(PATCH)], cwd=directory,
                                     capture_output=True, text=True, timeout=30)
            self.assertEqual(applied.returncode, 0, applied.stderr)
            code = between(target.read_text(), 'std::optional<gfx::Size> (*g_ardia_linux_app_window_size)(',
                           'bool BrowserWebContentsDelegate::IsWebContentsCreationOverridden(')
            source = pathlib.Path(directory) / 'program.cc'
            source.write_text(
                PROGRAM.replace('DELEGATE_CODE', code)
                .replace('HOST_CODE', inline_body(host, '  std::optional<gfx::Size> AppWindowSize(') + '\n  }')
                .replace('INSTALL_CODE', between(host, '    g_ardia_linux_app_window_size = [](', '    };\n') + '    };\n'))
            self.assertEqual(compile_and_run(self, 'file-picker', [source]), 'ok\n')


if __name__ == '__main__':
    unittest.main()
