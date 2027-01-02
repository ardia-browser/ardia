from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class PipLinuxControlsTests(unittest.TestCase):
    def test_layout_time_volume_and_wheel_math(self):
        compiler = shutil.which('c++')
        if not compiler:
            self.skipTest('C++ compiler unavailable')
        tests = Path(__file__).resolve().parent
        pip = tests.parent / 'pip'
        with tempfile.TemporaryDirectory(prefix='ardia-pip-linux-layout-') as scratch:
            binary = Path(scratch) / 'layout'
            subprocess.run(
                [
                    compiler,
                    '-std=c++20',
                    '-Wall',
                    '-Wextra',
                    '-Werror',
                    '-I',
                    str(pip),
                    str(tests / 'pip_linux_controls.cc'),
                    '-o',
                    str(binary),
                ],
                check=True,
            )
            subprocess.run([str(binary)], check=True, timeout=5)

    def test_linux_control_handlers_keys_wheel_and_mute(self):
        compiler = shutil.which('c++')
        if not compiler:
            self.skipTest('C++ compiler unavailable')
        tests = Path(__file__).resolve().parent
        pip = tests.parent / 'pip'
        controls_cc = (pip / 'ac_pip_linux_controls.cc').read_text()
        start = controls_cc.index('int ArdiaVideoOverlayWindow::GetNonClientComponent(')
        handlers = controls_cc[start:]

        harness = r'''
#include <algorithm>
#include <cassert>
#include <cmath>
#include <cstdint>
#include <optional>
#include <string>

#include "ac_pip_linux_layout.h"

constexpr int HTCLIENT = 1;
constexpr int HTCAPTION = 2;

namespace base {
struct TimeDelta {
  double sec = 0;
  bool is_positive() const { return sec > 0; }
  bool is_max() const { return std::isinf(sec); }
  double InSecondsF() const { return sec; }
};
struct TimeTicks {
  int64_t ms = 0;
  struct Diff {
    int64_t ms = 0;
    int64_t InMilliseconds() const { return ms; }
  };
  friend Diff operator-(TimeTicks a, TimeTicks b) { return {a.ms - b.ms}; }
};
inline std::u16string UTF8ToUTF16(const std::string& s) {
  return std::u16string(s.begin(), s.end());
}
struct Timer {
  int resets = 0;
  void Reset() { ++resets; }
};
}

namespace gfx {
struct Point {
  int x_ = 0, y_ = 0;
  int x() const { return x_; }
  int y() const { return y_; }
};
struct Rect {
  int x = 0, y = 0, w = 0, h = 0;
  bool Contains(const Point& p) const {
    return p.x() >= x && p.x() < x + w && p.y() >= y && p.y() < y + h;
  }
};
}

namespace ui {
enum class EventType { kMouseMoved, kMousewheel, kKeyPressed, kKeyReleased, kScroll };
enum KeyboardCode { VKEY_UNKNOWN, VKEY_K, VKEY_M, VKEY_UP, VKEY_DOWN, VKEY_LEFT, VKEY_RIGHT, VKEY_SPACE };
struct Event {
  EventType type_ = EventType::kMouseMoved;
  base::TimeTicks ts_{0};
  bool handled_ = false;
  EventType type() const { return type_; }
  base::TimeTicks time_stamp() const { return ts_; }
  void SetHandled() { handled_ = true; }
};
struct MouseWheelEvent : Event {
  int dy = 0;
  int y_offset() const { return dy; }
};
struct MouseEvent : MouseWheelEvent {
  const MouseWheelEvent* AsMouseWheelEvent() const { return this; }
};
struct ScrollEvent : Event {
  float dy = 0.0f;
  float y_offset() const { return dy; }
};
struct KeyEvent : Event {
  KeyboardCode code = VKEY_UNKNOWN;
  bool ctrl = false, alt = false, cmd = false;
  KeyboardCode key_code() const { return code; }
  bool IsControlDown() const { return ctrl; }
  bool IsAltDown() const { return alt; }
  bool IsCommandDown() const { return cmd; }
};
}

namespace views {
struct View {
  bool visible = true;
  gfx::Rect bounds{0, 0, 0, 0};
  bool GetVisible() const { return visible; }
  gfx::Rect GetMirroredBounds() const { return bounds; }
};
struct Label : View {
  std::u16string text;
  void SetText(std::u16string t) { text = std::move(t); }
};
}

struct ArdiaMuteButton : views::View {
  bool muted = false;
  void SetMuted(bool m) { muted = m; }
};
struct ArdiaVolumeStepButton : views::View {};
struct ArdiaProgressBar {
  std::optional<double> drag;
  std::optional<double> drag_fraction() const { return drag; }
};

namespace content {
struct WebContents {};
}

template <class T>
struct RawPtr {
  T* ptr = nullptr;
  T* get() const { return ptr; }
  T* operator->() const { return ptr; }
  explicit operator bool() const { return ptr != nullptr; }
};

static bool HasKnownDuration(bool live, base::TimeDelta d) {
  return !live && d.is_positive() && !d.is_max();
}

std::optional<double> (*g_ardia_pip_get_volume)(content::WebContents*) = nullptr;
bool (*g_ardia_pip_set_volume)(content::WebContents*, double) = nullptr;

struct Position {
  base::TimeDelta pos{0};
  base::TimeDelta dur{0};
  base::TimeDelta GetPosition() const { return pos; }
  base::TimeDelta duration() const { return dur; }
};

struct Controller {
  content::WebContents* wc = nullptr;
  bool muted = false;
  int mute_requests = 0;
  content::WebContents* GetWebContents() const { return wc; }
  bool GetMuteStatus() const { return muted; }
  void RequestMute(bool m) { muted = m; ++mute_requests; }
};

struct VideoOverlayWindowViews {
  int GetNonClientComponent(const gfx::Point&) { return HTCAPTION; }
};

struct ArdiaVideoOverlayWindow : VideoOverlayWindowViews {
  bool can_handle = true;
  bool overlay_shown = false;
  bool controls_visible = true;
  bool is_live_ = false;
  bool show_play_pause_button_ = true;
  int play_toggles = 0;
  int replays = 0;
  int forwards = 0;
  int layout_updates = 0;
  int reveals = 0;

  views::View vc_view;
  views::View replay_view;
  views::View forward_view;
  views::Label time_label_obj;
  ArdiaMuteButton mute_btn_obj;
  ArdiaVolumeStepButton vol_down_obj;
  views::Label vol_label_obj;
  ArdiaVolumeStepButton vol_up_obj;
  ArdiaProgressBar progress_obj;
  Controller ctrl_obj;

  RawPtr<views::View> vc_controls_container_view_{&vc_view};
  RawPtr<views::View> replay_10_seconds_button_{&replay_view};
  RawPtr<views::View> forward_10_seconds_button_{&forward_view};
  RawPtr<views::Label> ac_time_label_{&time_label_obj};
  RawPtr<ArdiaMuteButton> ac_mute_button_{&mute_btn_obj};
  RawPtr<ArdiaVolumeStepButton> ac_volume_down_button_{&vol_down_obj};
  RawPtr<views::Label> ac_volume_label_{&vol_label_obj};
  RawPtr<ArdiaVolumeStepButton> ac_volume_up_button_{&vol_up_obj};
  RawPtr<ArdiaProgressBar> ac_progress_bar_{&progress_obj};
  RawPtr<Controller> controller_{&ctrl_obj};

  Position position_;
  base::Timer hide_controls_timer_;
  std::optional<double> ac_volume_;
  double ac_last_audible_volume_ = 0.5;
  std::string ac_last_time_text_;
  std::string ac_last_volume_text_;
  ardia_pip_linux::VolumeWheelAccumulator ac_wheel_;

  ArdiaVideoOverlayWindow() {
    vc_view.visible = false;
    mute_btn_obj.bounds = {150, 110, 28, 28};
    vol_down_obj.bounds = {180, 110, 24, 28};
    vol_up_obj.bounds = {244, 110, 24, 28};
  }

  bool CanHandleInput() const { return can_handle; }
  bool IsOverlayViewShown() const { return overlay_shown; }
  bool AreControlsVisible() const { return controls_visible; }
  void TogglePlayPause() { ++play_toggles; }
  void Replay10Seconds() { ++replays; }
  void Forward10Seconds() { ++forwards; }
  void OnUpdateControlsBounds() { ++layout_updates; }
  void UpdateControlsVisibility(bool visible) { if (visible) ++reveals; }

  int GetNonClientComponent(const gfx::Point& point);
  void OnLinuxVolumeChanged(content::WebContents* contents, std::optional<double> volume);
  void OnWindowShown();
  void OnWindowHidden();
  bool HandleControlsMouseEvent(ui::MouseEvent* event);
  bool HandleControlsKeyEvent(ui::KeyEvent* event);
  bool HandleControlsScrollEvent(ui::ScrollEvent* event);
  bool HitTestsLinuxControls(const gfx::Point& point) const;
  void RefreshLinuxVolume();
  void SyncLinuxVolumeUi(std::optional<bool> muted_override = std::nullopt);
  void SyncLinuxTimeLabel();
  void ToggleLinuxMute();
  void NudgeLinuxVolume(int steps);
  void RevealLinuxControls();
};

#include "handlers.inc"

static double g_page_volume = 0.6;
static int g_set_calls = 0;

int main() {
  content::WebContents page, other;
  g_ardia_pip_get_volume = [](content::WebContents*) -> std::optional<double> {
    return g_page_volume;
  };
  g_ardia_pip_set_volume = [](content::WebContents*, double v) -> bool {
    g_page_volume = v;
    ++g_set_calls;
    return true;
  };

  ArdiaVideoOverlayWindow w;
  w.ctrl_obj.wc = &page;
  w.OnWindowShown();
  assert(w.ac_volume_.has_value() && std::fabs(*w.ac_volume_ - 0.6) < 1e-9);
  assert(w.ac_last_volume_text_ == "60%");
  assert(!w.mute_btn_obj.muted);

  assert(w.GetNonClientComponent({160, 120}) == HTCLIENT);
  assert(w.GetNonClientComponent({185, 120}) == HTCLIENT);
  assert(w.GetNonClientComponent({250, 120}) == HTCLIENT);
  assert(w.GetNonClientComponent({20, 20}) == HTCAPTION);
  w.controls_visible = false;
  assert(w.GetNonClientComponent({160, 120}) == HTCAPTION);
  w.controls_visible = true;

  ui::KeyEvent key;
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_K;
  assert(w.HandleControlsKeyEvent(&key) && key.handled_ && w.play_toggles == 1);

  key = {};
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_M;
  key.ctrl = true;
  assert(!w.HandleControlsKeyEvent(&key) && !key.handled_ && !w.ctrl_obj.muted);

  key = {};
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_M;
  assert(w.HandleControlsKeyEvent(&key) && w.ctrl_obj.muted);
  assert(w.mute_btn_obj.muted && w.ac_last_volume_text_ == "0%");

  w.OnLinuxVolumeChanged(&page, 0.0);
  assert(w.ac_last_volume_text_ == "0%");
  w.OnLinuxVolumeChanged(&other, 0.9);
  assert(w.ac_last_volume_text_ == "0%");

  key = {};
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_M;
  assert(w.HandleControlsKeyEvent(&key) && !w.ctrl_obj.muted);
  assert(w.ac_last_volume_text_ == "60%");

  key = {};
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_UP;
  assert(w.HandleControlsKeyEvent(&key) && std::fabs(g_page_volume - 0.65) < 1e-9);
  assert(w.ac_last_volume_text_ == "65%");

  key = {};
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_DOWN;
  assert(w.HandleControlsKeyEvent(&key) && std::fabs(g_page_volume - 0.60) < 1e-9);

  key = {};
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_LEFT;
  assert(w.HandleControlsKeyEvent(&key) && w.replays == 1);
  key = {};
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_RIGHT;
  assert(w.HandleControlsKeyEvent(&key) && w.forwards == 1);

  w.is_live_ = true;
  key = {};
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_RIGHT;
  assert(!w.HandleControlsKeyEvent(&key) && w.forwards == 1);
  w.is_live_ = false;

  ui::MouseEvent wheel;
  wheel.type_ = ui::EventType::kMousewheel;
  wheel.dy = 120;
  wheel.ts_ = {100};
  assert(w.HandleControlsMouseEvent(&wheel) && wheel.handled_);
  assert(std::fabs(g_page_volume - 0.65) < 1e-9);

  ui::ScrollEvent scroll;
  scroll.type_ = ui::EventType::kScroll;
  scroll.dy = -12.0f;
  scroll.ts_ = {150};
  assert(w.HandleControlsScrollEvent(&scroll) && scroll.handled_);
  assert(std::fabs(g_page_volume - 0.60) < 1e-9);

  w.position_ = {{95.0}, {600.0}};
  w.SyncLinuxTimeLabel();
  assert(w.ac_last_time_text_ == "1:35 / 10:00");
  w.progress_obj.drag = 0.5;
  w.SyncLinuxTimeLabel();
  assert(w.ac_last_time_text_ == "5:00 / 10:00");
  w.progress_obj.drag.reset();
  w.is_live_ = true;
  w.SyncLinuxTimeLabel();
  assert(w.ac_last_time_text_.empty());

  w.vc_view.visible = true;
  key = {};
  key.type_ = ui::EventType::kKeyPressed;
  key.code = ui::VKEY_UP;
  assert(!w.HandleControlsKeyEvent(&key));
  wheel = {};
  wheel.type_ = ui::EventType::kMousewheel;
  wheel.dy = 120;
  assert(!w.HandleControlsMouseEvent(&wheel));
  assert(w.GetNonClientComponent({160, 120}) == HTCAPTION);

  return 0;
}
'''

        with tempfile.TemporaryDirectory(prefix='ardia-pip-linux-handlers-') as scratch:
            root = Path(scratch)
            (root / 'handlers.inc').write_text(handlers)
            cpp = root / 'harness.cc'
            cpp.write_text(harness)
            binary = root / 'handlers'
            subprocess.run(
                [
                    compiler,
                    '-std=c++20',
                    '-Wall',
                    '-Wextra',
                    '-Werror',
                    '-I',
                    str(pip),
                    '-I',
                    str(root),
                    str(cpp),
                    '-o',
                    str(binary),
                ],
                check=True,
            )
            subprocess.run([str(binary)], check=True, timeout=5)

    def test_linux_app_host_installs_and_clears_volume_hooks(self):
        engine = Path(__file__).resolve().parents[6]
        host = (engine / 'linux/src/ardia/linux/ac_linux_app_host.cc').read_text()
        self.assertIn('g_ardia_pip_get_volume =', host)
        self.assertIn('g_ardia_pip_set_volume = &ardia::desktop::SetDesktopMediaVolume;', host)
        self.assertIn('DesktopTabObserver::SetMediaVolumeObserver(\n        &NotifyArdiaPictureInPictureVolumeChanged);', host)
        self.assertGreaterEqual(host.count('g_ardia_pip_get_volume = nullptr;'), 2)
        self.assertGreaterEqual(host.count('g_ardia_pip_set_volume = nullptr;'), 2)
        self.assertGreaterEqual(host.count('DesktopTabObserver::SetMediaVolumeObserver(nullptr);'), 2)


if __name__ == '__main__':
    unittest.main()
