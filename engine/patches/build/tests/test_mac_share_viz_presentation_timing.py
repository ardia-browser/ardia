from pathlib import Path
import shutil
import subprocess
import unittest


PATCHES = Path(__file__).resolve().parents[2]
PATCH = 'chromium-mac-share-viz-presentation-timing.patch'


def excerpt(code, begin, end):
    start = code.index(begin)
    return code[start:code.index(end, start)]


class MacPresentationTimingTests(unittest.TestCase):
    def setUp(self):
        self.code = '\n'.join(line[1:] for line in (PATCHES / PATCH).read_text().splitlines()
                              if line.startswith(('+', ' ')))

    def test_only_matching_immediate_frames_can_release_the_gpu_callback(self):
        self.assertIn(f'chromium {PATCH} mac', (PATCHES / 'series').read_text().splitlines())
        self.assertIn('if (created_external_begin_frame_source_mac) {\n      impl->display_->EnableSharedPresentationTiming(', self.code)
        self.assertIn('!ui::DisplayLinkMac::SupportsCADisplayLinkInGPU()', self.code)
        self.assertIn('!ui::DisplayLinkMac::SupportsDisplayLinkMacInBrowser()', self.code)
        self.assertIn('if (!link || link->HasOneRef())', self.code)
        self.assertIn('if (timing.callback == frame_time) {\n      data.presentation_timing = timing;', self.code)
        self.assertIn('display_->SetPresentationDisplayID(display_id);', self.code)
        self.assertIn('presentation_clock_start_ = base::TimeTicks::Now();', self.code)
        self.assertIn('wait_for_video_upscale || features::IsVSyncAligned()', self.code)
        self.assertIn('ca_layer_tree_coordinator_->NumPendingSwaps());', self.code)
        self.assertIn('if (vsync_callback_mac_ && !share_timing)', self.code)
        self.assertIn('if (!share_timing && display_link_mac_ && !vsync_callback_mac_)', self.code)
        self.assertIn('if (share_timing && !vsync_callback_mac_)', self.code)
        self.assertIn('current_display_time_ = data.presentation_timing.current;', self.code)
        self.assertIn('next_display_time_ = data.presentation_timing.next;', self.code)
        self.assertIn('frame_interval_ = data.presentation_timing.interval;', self.code)

    def test_hardware_ticks_and_clock_changes(self):
        compiler = shutil.which('c++')
        if not compiler:
            self.skipTest('C++ compiler unavailable')
        timing = excerpt(self.code, 'struct PresentationTiming {', '\n#endif')
        tick = excerpt(self.code, 'void Tick(ui::VSyncParamsMac params)', '\n  const int64_t display_id;')
        predicate = excerpt(self.code, 'bool CanShareVizTiming(', '\n#endif')
        apply = excerpt(self.code, 'if (share_timing && !vsync_callback_mac_)',
                        'if (!share_timing && display_link_mac_')
        source = FIXTURE.replace('@timing', timing).replace('@tick', tick).replace('@predicate', predicate)
        source = source.replace('@apply', apply)
        subprocess.run([compiler, '-x', 'c++', '-std=c++20', '-Wall', '-Wextra', '-Werror', '-fsyntax-only', '-'],
                       text=True, input=source, check=True)


FIXTURE = r'''
#include <compare>
#include <cstdint>
namespace base {
struct Instant {
  int64_t us = 0;
  constexpr bool is_null() const { return us == 0; }
  constexpr bool is_positive() const { return us > 0; }
  constexpr auto operator<=>(const Instant&) const = default;
  constexpr Instant operator+(Instant b) const { return {us + b.us}; }
  constexpr Instant operator-(Instant b) const { return {us - b.us}; }
  constexpr Instant operator*(int n) const { return {us * n}; }
};
using TimeTicks = Instant;
using TimeDelta = Instant;
constexpr TimeDelta Microseconds(int us) { return {us}; }
}
namespace gfx {
struct FrameData {
  bool is_handling_interaction = false;
  @timing
};
}
namespace ui {
struct VSyncParamsMac {
  bool display_times_valid, callback_times_valid;
  base::TimeTicks callback_timebase, display_timebase;
  base::TimeDelta callback_interval, display_interval;
};
}
struct Clock {
  int64_t display_id = 7;
  int ticks_left = 8;
  gfx::FrameData::PresentationTiming timing;
  struct Observer {
    bool active = true;
    constexpr void reset() { active = false; }
  } observer;
  constexpr @tick
};
constexpr @predicate
constexpr void TRACE_EVENT_INSTANT(const char*, const char*) {}
struct Overlay {
  bool vsync_callback_mac_ = false;
  bool using_shared_timing_ = false;
  base::TimeTicks current_display_time_, next_display_time_;
  base::TimeDelta frame_interval_;
  constexpr void present(const gfx::FrameData& data, bool share_timing) {
    @apply
  }
};
constexpr bool check(int period) {
  Clock clock;
  gfx::FrameData frame;
  auto deliver = [&](int t, int iv, bool valid = true) {
    clock.Tick({valid, true, {t}, {t + iv + iv / 2}, {iv}, {iv}});
    frame.presentation_timing = clock.timing;
  };
  auto can = [&](int at, int display = 7, int start = 1, bool delayed = false, int pending = 1) {
    return CanShareVizTiming(frame, display, {start}, {at}, delayed, pending);
  };
  const int t = period * 10;
  deliver(t - period, period);
  if (can(t - period)) return false;
  deliver(t, period);
  if (!can(t) || !can(t + period / 2 - 1) || !can(t + period / 2 + 1)) return false;
  Overlay overlay;
  overlay.present(frame, can(t));
  if (overlay.frame_interval_.us != period || overlay.next_display_time_.is_null()) return false;
  if (can(t - 1) || can(t + period) || can(t, 8) || can(t, 7, t + 1)) return false;
  if (can(t, 7, t - period + 1) || !can(t, 7, t - period)) return false;
  if (can(t, 7, 1, true) || can(t, 7, 1, false, 2)) return false;
  frame.is_handling_interaction = true;
  if (can(t)) return false;
  frame.is_handling_interaction = false;
  deliver(t + period * 2, period);
  if (can(t + period * 2)) return false;
  deliver(t + period * 3, period * 2);
  if (can(t + period * 3)) return false;
  overlay.present(frame, can(t + period * 3));
  if (!overlay.current_display_time_.is_null() || !overlay.next_display_time_.is_null() ||
      !overlay.frame_interval_.is_null()) return false;
  overlay.vsync_callback_mac_ = true;
  overlay.frame_interval_ = {period * 2};
  overlay.present(frame, false);
  if (overlay.frame_interval_.us != period * 2) return false;
  deliver(t + period * 5, period * 2);
  if (!can(t + period * 5)) return false;
  deliver(t + period * 7, period * 2, false);
  if (can(t + period * 7)) return false;
  deliver(t + period * 9, period * 2);
  if (can(t + period * 9)) return false;
  deliver(t + period * 11, period * 2);
  return !clock.observer.active && !can(t + period * 11);
}
static_assert(check(8333));
static_assert(check(16666));
static_assert(check(6944));
'''
