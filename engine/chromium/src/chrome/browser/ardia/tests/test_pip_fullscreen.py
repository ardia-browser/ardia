from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class PipFullscreenTests(unittest.TestCase):
    def test_double_click_fullscreen_restore_and_native_exit(self):
        compiler = shutil.which('c++')
        if not compiler:
            self.skipTest('C++ compiler unavailable')
        pip = Path(__file__).resolve().parents[1] / 'pip'
        source = (pip / 'ac_pip_window.cc').read_text()
        header = (pip / 'ac_pip_window.h').read_text()
        toggle_start = header.index('void ToggleFullscreen() {')
        toggle_end = header.index('\n  void HideIdleControlsUnlessPointerOnControl()', toggle_start)
        toggle = header[toggle_start:toggle_end]
        mouse_start = source.index('void ArdiaVideoOverlayWindow::OnMouseEvent(')
        mouse_end = source.index('\nvoid ArdiaVideoOverlayWindow::OnKeyEvent(', mouse_start)
        mouse = source[mouse_start:mouse_end].replace(
            'void ArdiaVideoOverlayWindow::', 'void ')
        size_start = source.index('void ArdiaVideoOverlayWindow::OnNativeWidgetSizeChanged(')
        size_end = source.index('\nvoid ArdiaVideoOverlayWindow::MaybeSaveBounds(', size_start)
        size = source[size_start:size_end].replace(
            'void ArdiaVideoOverlayWindow::', 'void ')
        save_start = source.index('void ArdiaVideoOverlayWindow::MaybeSaveBounds(')
        save_end = source.index('\nvoid ArdiaVideoOverlayWindow::SavePendingBounds(', save_start)
        save = source[save_start:save_end]
        prelude = r'''
#include <cassert>
#include <optional>
namespace gfx {
struct Size {};
struct Rect {
  int x;
  int y;
  int width;
  int height;
  bool operator==(const Rect&) const = default;
};
}
namespace ui {
enum class EventType { kMousePressed, kMouseReleased };
struct MouseEvent {
  EventType event_type;
  int click_count;
  bool left;
  bool handled_ = false;
  bool control = false;
  EventType type() const { return event_type; }
  bool handled() const { return handled_; }
  int GetClickCount() const { return click_count; }
  bool IsOnlyLeftMouseButton() const { return left; }
  void SetHandled() { handled_ = true; }
};
}
class VideoOverlayWindowViews {
 public:
  bool fullscreen = false;
  int base_mouse_events = 0;
  gfx::Rect bounds{100, 120, 400, 225};
  gfx::Rect restore_bounds{100, 120, 400, 225};
  bool CanHandleInput() const { return true; }
  bool IsFullscreen() const { return fullscreen; }
  gfx::Rect GetBounds() const { return bounds; }
  void SetBounds(const gfx::Rect& value) { bounds = value; }
  void SetFullscreen(bool value) {
    if (value) {
      bounds_before_fullscreen = bounds;
      fullscreen = true;
      bounds = {0, 0, 1920, 1080};
    } else {
      fullscreen = false;
      bounds = bounds_before_fullscreen;
    }
  }
  void OnMouseCaptureLost() {}
  void ReleaseCapture() {}
  void OnMouseEvent(ui::MouseEvent* event) {
    ++base_mouse_events;
    if (event->control) event->SetHandled();
  }
  void OnNativeWidgetSizeChanged(const gfx::Size&) {}
 private:
  gfx::Rect bounds_before_fullscreen{100, 120, 400, 225};
};
class ArdiaVideoOverlayWindow : public VideoOverlayWindowViews {
 public:
  std::optional<gfx::Rect> ac_fullscreen_restore_bounds_;
  int save_checks = 0;
  void SavePendingBounds() {}
  void MaybeSaveBounds() { ++save_checks; }
'''
        postlude = r'''
};
int main() {
  ArdiaVideoOverlayWindow window;
  const gfx::Rect initial = window.GetBounds();
  ui::MouseEvent single{ui::EventType::kMousePressed, 1, true};
  window.OnMouseEvent(&single);
  assert(window.base_mouse_events == 1 && !window.IsFullscreen());
  ui::MouseEvent control{ui::EventType::kMousePressed, 2, true};
  control.control = true;
  window.OnMouseEvent(&control);
  assert(control.handled() && !window.IsFullscreen());
  auto double_click = [&window] {
    ui::MouseEvent press{ui::EventType::kMousePressed, 2, true};
    window.OnMouseEvent(&press);
  };
  double_click();
  assert(window.IsFullscreen());
  assert(window.ac_fullscreen_restore_bounds_ == initial);
  ui::MouseEvent release{ui::EventType::kMouseReleased, 2, true};
  window.OnMouseEvent(&release);
  assert(window.IsFullscreen());
  double_click();
  assert(!window.IsFullscreen() && window.GetBounds() == initial);
  assert(!window.ac_fullscreen_restore_bounds_);
  double_click();
  assert(window.IsFullscreen());
  window.SetFullscreen(false);
  window.OnNativeWidgetSizeChanged({});
  assert(!window.ac_fullscreen_restore_bounds_);
  const gfx::Rect moved{240, 260, 440, 248};
  window.SetBounds(moved);
  double_click();
  assert(window.IsFullscreen());
  assert(window.ac_fullscreen_restore_bounds_ == moved);
}
'''
        with tempfile.TemporaryDirectory(prefix='ardia-pip-fullscreen-') as directory:
            root = Path(directory)
            (root / 'toggle.inc').write_text(toggle)
            (root / 'mouse.inc').write_text(mouse)
            (root / 'size.inc').write_text(size)
            (root / 'fixture.cc').write_text(
                prelude + '\n#include "toggle.inc"\n#include "mouse.inc"\n#include "size.inc"\n' + postlude)
            binary = root / 'fixture'
            subprocess.run([compiler, '-std=c++20', '-Wall', '-Wextra', '-Werror',
                            str(root / 'fixture.cc'), '-o', str(binary)], check=True)
            subprocess.run([str(binary)], check=True, timeout=3)
        self.assertIn('!IsFullscreen() && !ac_fullscreen_restore_bounds_', save)


if __name__ == '__main__':
    unittest.main()
