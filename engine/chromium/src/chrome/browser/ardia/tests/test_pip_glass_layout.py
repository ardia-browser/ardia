from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

TESTS = Path(__file__).resolve().parent
PIP = TESTS.parent / 'pip'
NATIVE_UI_TYPES = '''#pragma once
#import <AppKit/AppKit.h>
namespace gfx {
struct NativeWindow {
  NSWindow* window;
  NSWindow* GetNativeNSWindow() const { return window; }
};
}
'''
CLICK_PRELUDE = r'''
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <functional>
#include <memory>

#include "ac_pip_glass_layout.h"

#define BUILDFLAG(flag) flag
#define IS_MAC 1

namespace gfx {
struct Size {
  int w, h;
  int width() const { return w; }
  int height() const { return h; }
};
struct Rect {
  int x = 0, y = 0, w = 0, h = 0;
  Size size() const { return {w, h}; }
  bool Contains(int px, int py) const { return px >= x && px < x + w && py >= y && py < y + h; }
};
struct RectF {
  float x, y, w, h;
};
Rect ToEnclosingRect(const RectF& r) {
  const int x = std::floor(r.x), y = std::floor(r.y);
  return {x, y, static_cast<int>(std::ceil(r.x + r.w)) - x, static_cast<int>(std::ceil(r.y + r.h)) - y};
}
}

namespace base {
template <class T> T* Unretained(T* value) { return value; }
auto BindRepeating(auto callback, auto* target) { return std::bind_front(callback, target); }
}

struct View {
  gfx::Rect bounds;
  bool visible = true;
  std::function<void()> pressed;
  View() = default;
  explicit View(std::function<void()> callback) : pressed(std::move(callback)) {}
  void SetBoundsRect(gfx::Rect rect) { bounds = rect; }
  void SetVisible(bool value) { visible = value; }
  bool GetVisible() const { return visible; }
  void SetTrack(int, int) {}
};
using ArdiaBackToTabButton = View;
using ArdiaCloseButton = View;

template <class T> T* ReplaceView(T*, std::unique_ptr<T> replacement) { return replacement.release(); }

constexpr int kArdiaPipButtonMargin = 12;
constexpr int kArdiaPipButtonSize = 28;
constexpr int kCloseFade = 100;
bool g_ardia_pip_close_pauses_video = false;

struct PictureInPictureWindowManager {
  enum class UiBehavior { kNone, kCloseWindowOnly, kCloseWindowAndFocusOpener };
  UiBehavior last = UiBehavior::kNone;
  static PictureInPictureWindowManager* GetInstance() {
    static PictureInPictureWindowManager manager;
    return &manager;
  }
  void ExitPictureInPictureViaWindowUi(UiBehavior behavior) { last = behavior; }
};

struct Duration {
  bool is_max() const { return false; }
  double InSecondsF() const { return 900; }
};
struct MediaPosition {
  Duration duration() const { return {}; }
};

struct VideoOverlayWindowViews {
  void OnUpdateControlsBounds() {}
};
'''
CLICK_SCENARIOS = r'''
int main() {
  ArdiaVideoOverlayWindow window;
  window.SetUpCornerButtons();
  window.OnUpdateControlsBounds();
  using Behavior = PictureInPictureWindowManager::UiBehavior;
  auto click = [&](int x, int y) {
    auto* manager = PictureInPictureWindowManager::GetInstance();
    manager->last = Behavior::kNone;
    for (View* button : {window.close_controls_view_, window.back_to_tab_button_}) {
      if (button->visible && button->bounds.Contains(x, y)) {
        button->pressed();
      }
    }
    return manager->last;
  };
  int wrong = 0;
  if (click(23, 23) != Behavior::kCloseWindowOnly) {
    std::fprintf(stderr, "top left must close the window, as WebKit's does\n");
    ++wrong;
  }
  if (click(414, 23) != Behavior::kCloseWindowAndFocusOpener) {
    std::fprintf(stderr, "top right must go back to the tab, as WebKit's does\n");
    ++wrong;
  }
  std::printf("%d of 2 corner clicks did the wrong thing\n", wrong);
  return wrong == 0 ? 0 : 1;
}
'''


def method(source, signature):
    start = source.index(signature)
    return source[start:source.index('\n}', start) + 2]


def corner_click_fixture(overlay):
    wiring = overlay[overlay.index('  back_to_tab_button_ = ReplaceView('):
                     overlay.index('  auto play_pause = ')]
    members = '''
  View* title_view_ = new View;
  View* favicon_view_ = new View;
  View* origin_ = new View;
  View* minimize_button_ = new View;
  View* close_controls_view_ = new View;
  View* back_to_tab_button_ = new View;
  View* play_pause_controls_view_ = new View;
  View* replay_10_seconds_button_ = new View;
  View* forward_10_seconds_button_ = new View;
  View* ac_progress_bar_ = new View;
  View* progress_view_ = new View;
  View* timestamp_ = new View;
  View* live_status_ = new View;
  View* live_caption_button_ = new View;
  View* toggle_mute_button_ = nullptr;
  View* previous_track_controls_view_ = new View;
  View* next_track_controls_view_ = new View;
  View* vc_controls_container_view_ = new View;
  ardia_pip_glass::Layout ac_glass_layout_;
  MediaPosition position_;
  bool is_live_ = false;
  int ac_hide_fade_ = 0;
  gfx::Rect GetBounds() const { return {0, 0, 437, 245}; }
  bool CanHandleInput() const { return true; }
  void CloseAndPauseIfAvailable() {}
  void PushGlassState() {}
'''
    methods = '\n'.join(method(overlay, 'void ArdiaVideoOverlayWindow::' + name + '(')
                        for name in ('OnUpdateControlsBounds', 'OnCloseButtonPressed'))
    return '\n'.join([
        CLICK_PRELUDE,
        method(overlay, 'gfx::Rect ToRect('),
        'struct ArdiaVideoOverlayWindow : VideoOverlayWindowViews {',
        members,
        '  void SetUpCornerButtons() {',
        wiring,
        '  }',
        '  void OnUpdateControlsBounds();',
        '  void OnCloseButtonPressed();',
        '};',
        methods,
        CLICK_SCENARIOS,
    ])


class PipGlassLayoutTests(unittest.TestCase):
    def test_a_corner_click_does_what_it_does_in_the_webkit_window(self):
        compiler = shutil.which('c++')
        if not compiler:
            self.skipTest('C++ compiler unavailable')
        with tempfile.TemporaryDirectory(prefix='ardia-pip-clicks-') as directory:
            source = Path(directory) / 'clicks.cc'
            source.write_text(corner_click_fixture((PIP / 'ac_pip_window.cc').read_text()))
            binary = Path(directory) / 'clicks'
            subprocess.run([compiler, '-std=c++20', '-Wall', '-Wextra', '-Werror', '-I', str(PIP),
                            str(source), '-o', str(binary)], check=True)
            result = subprocess.run([str(binary)], capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_layout_sizes_controls_and_fits_every_window_size(self):
        compiler = shutil.which('c++')
        if not compiler:
            self.skipTest('C++ compiler unavailable')
        with tempfile.TemporaryDirectory(prefix='ardia-pip-glass-') as directory:
            binary = Path(directory) / 'layout'
            subprocess.run([compiler, '-std=c++20', '-Wall', '-Wextra', '-Werror', '-I', str(PIP),
                            str(TESTS / 'pip_glass_layout.cc'), '-o', str(binary)], check=True)
            subprocess.run([str(binary)], check=True, timeout=10)

    @unittest.skipUnless(sys.platform == 'darwin' and shutil.which('clang++'), 'macOS AppKit is required')
    def test_overlay_keeps_clear_untinted_glass_active_without_key_focus(self):
        with tempfile.TemporaryDirectory(prefix='ardia-pip-glass-mac-') as directory:
            shim = Path(directory) / 'shim' / 'ui' / 'gfx'
            shim.mkdir(parents=True)
            (shim / 'native_ui_types.h').write_text(NATIVE_UI_TYPES)
            binary = Path(directory) / 'glass'
            build = subprocess.run([
                'clang++', '-std=c++20', '-fobjc-arc', '-Wall', '-Werror',
                '-I', str(TESTS.parents[3]), '-I', str(shim.parents[1]),
                str(TESTS / 'pip_glass_mac.mm'), str(PIP / 'ac_pip_glass_mac.mm'),
                str(PIP / 'ac_pip_glass_controls_mac.mm'),
                '-framework', 'Cocoa', '-framework', 'QuartzCore', '-o', str(binary),
            ], capture_output=True, text=True, timeout=180)
            self.assertEqual(build.returncode, 0, build.stderr)
            result = subprocess.run([str(binary)], capture_output=True, text=True, timeout=30)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn('pip glass mac passed', result.stdout)


if __name__ == '__main__':
    unittest.main()
