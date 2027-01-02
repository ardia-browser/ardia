#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <limits>
#include <string>
#include <utility>

#include "ac_pip_linux_layout.h"

using namespace ardia_pip_linux;

int failures = 0;

void Expect(bool condition, const char* what, int width = 0, int height = 0) {
  if (!condition) {
    std::fprintf(stderr, "%dx%d: %s\n", width, height, what);
    ++failures;
  }
}

bool Inside(const Box& inner, int width, int height) {
  return inner.x >= kMargin && inner.y >= kTopClearance &&
         inner.right() <= width - kMargin && inner.bottom() <= height - kMargin;
}

void CheckLayoutGrid() {
  for (int width = 120; width <= 1400; width += 29) {
    for (int height = 80; height <= 800; height += 23) {
      for (bool live : {false, true}) {
        for (bool has_duration : {false, true}) {
          for (bool has_volume : {false, true}) {
            const Layout layout =
                LayoutFor(width, height, live, has_duration, has_volume);
            const Box boxes[] = {
                layout.time_label, layout.mute, layout.volume_down,
                layout.volume_label, layout.volume_up};
            for (const Box& box : boxes) {
              Expect(box.empty() || Inside(box, width, height),
                     "every shown control stays inside window margins", width,
                     height);
            }
            for (size_t i = 0; i < 5; ++i) {
              for (size_t j = i + 1; j < 5; ++j) {
                Expect(!boxes[i].Intersects(boxes[j]),
                       "no two bottom controls intersect", width, height);
              }
            }
            if (live || !has_duration) {
              Expect(!layout.shows_time && layout.time_label.empty(),
                     "live or unknown duration hides time label", width,
                     height);
            }
            if (!has_volume) {
              Expect(!layout.shows_volume && layout.volume_down.empty() &&
                         layout.volume_label.empty() &&
                         layout.volume_up.empty(),
                     "missing volume hides volume step controls", width,
                     height);
            }
            if (width >= 284 && height >= 160) {
              Expect(layout.shows_mute, "minimum PiP size always shows mute",
                     width, height);
              Expect(layout.shows_volume == has_volume,
                     "minimum PiP size shows volume cluster when available",
                     width, height);
              Expect(layout.shows_time == (!live && has_duration),
                     "minimum PiP size shows time label for VOD", width,
                     height);
              const int play_bottom = (height + 1) / 2 + 24;
              Expect(layout.mute.y >= play_bottom,
                     "bottom row clears centered play button", width, height);
              if (!live && has_duration) {
                const int progress_slop_top =
                    height - kProgressBottomMargin - kProgressHeight -
                    kProgressSlopY;
                Expect(layout.mute.bottom() <= progress_slop_top,
                       "bottom row clears progress bar scrub area", width,
                       height);
              }
            }
          }
        }
      }
    }
  }
}

void CheckNarrowDegradation() {
  const Layout mute_only = LayoutFor(100, 180, false, true, true);
  Expect(mute_only.shows_mute && !mute_only.shows_volume &&
             !mute_only.shows_time,
         "very narrow window falls back to mute only", 100, 180);

  const Layout no_time = LayoutFor(180, 180, false, true, true);
  Expect(no_time.shows_mute && no_time.shows_volume && !no_time.shows_time,
         "narrow window hides time label before volume controls", 180, 180);

  const Layout live = LayoutFor(284, 160, true, false, true);
  Expect(live.mute.bottom() == 160 - kMargin,
         "live layout sits flush with bottom margin", 284, 160);
}

void CheckTimeFormatting() {
  const std::pair<double, const char*> clock_cases[] = {
      {0, "0:00"},       {59.9, "0:59"},  {60, "1:00"},
      {236, "3:56"},     {664, "11:04"},  {3600, "1:00:00"},
      {3725, "1:02:05"}, {-5, "0:00"},    {NAN, "0:00"},
      {INFINITY, "0:00"}};
  for (const auto& [seconds, want] : clock_cases) {
    Expect(FormatClock(seconds) == want, "FormatClock matches expected");
  }
  Expect(FormatElapsedTotal(83.7, 754.2) == "1:23 / 12:34",
         "FormatElapsedTotal formats M:SS / M:SS");
  Expect(FormatElapsedTotal(999.0, 120.0) == "2:00 / 2:00",
         "FormatElapsedTotal clamps elapsed to duration");
  Expect(FormatElapsedTotal(-10.0, 120.0) == "0:00 / 2:00",
         "FormatElapsedTotal clamps negative elapsed to 0:00");
  Expect(FormatElapsedTotal(10.0, 0.0).empty(),
         "zero duration yields empty time string");
  Expect(FormatElapsedTotal(10.0, NAN).empty(),
         "NaN duration yields empty time string");
}

void CheckVolumeMath() {
  Expect(ClampVolume(-0.5) == 0.0, "negative volume clamps to 0");
  Expect(ClampVolume(1.5) == 1.0, "overflow volume clamps to 1");
  Expect(ClampVolume(NAN) == 0.0, "NaN volume clamps to 0");
  Expect(VolumePercent(0.75, false) == 75, "75% unmuted");
  Expect(VolumePercent(0.75, true) == 0, "muted reports 0%");
  Expect(FormatVolumePercent(0.35, false) == "35%", "formats percent");
  Expect(FormatVolumePercent(0.8, true) == "0%", "muted formats as 0%");

  double v = 0.0;
  for (int i = 0; i < 20; ++i) {
    v = StepVolume(v, false, 1);
  }
  Expect(std::fabs(v - 1.0) < 1e-9, "20 steps of 5% reach 100% cleanly");
  Expect(StepVolume(1.0, false, 1) == 1.0, "stepping up at 100% clamps");
  Expect(StepVolume(0.0, false, -1) == 0.0, "stepping down at 0% clamps");
  Expect(StepVolume(0.6, true, 1) == 0.05,
         "stepping up while muted starts at 5%");
  Expect(StepVolume(0.6, true, -1) == 0.0,
         "stepping down while muted stays at 0%");
}

void CheckWheelAccumulator() {
  VolumeWheelAccumulator wheel;
  Expect(wheel.OnWheel(120, true, 100) == 1, "discrete notch up yields +1");
  Expect(wheel.OnWheel(-120, true, 150) == -1, "discrete notch down yields -1");
  Expect(wheel.OnWheel(240, true, 180) == 2, "two notches up yield +2");
  Expect(wheel.OnWheel(0, true, 190) == 0, "zero delta yields 0");
  Expect(wheel.OnWheel(NAN, false, 195) == 0, "NaN delta yields 0");

  wheel.Reset();
  Expect(wheel.OnWheel(5, false, 1000, 40.0f) == 0,
         "initial small motion below turn threshold waits");
  Expect(wheel.OnWheel(6, false, 1010, 40.0f) == 1,
         "crossing turn threshold starts heading up with +1");
  Expect(wheel.OnWheel(-4, false, 1020, 40.0f) == 0,
         "tiny opposite jitter does not turn volume down");
  Expect(wheel.OnWheel(20, false, 1030, 40.0f) == 0,
         "continued upward travel below step accumulates");
  Expect(wheel.OnWheel(25, false, 1040, 40.0f) == 1,
         "reaching 40px step emits +1 and keeps remainder");
  Expect(wheel.OnWheel(35, false, 1050, 40.0f) == 1,
         "5px remainder + 35px emits next +1");
  Expect(wheel.OnWheel(-12, false, 1060, 40.0f) == -1,
         "deliberate reversal past threshold flips direction");
  Expect(wheel.OnWheel(12, false, 1500, 40.0f) == 1,
         "pause over 200ms resets heading cleanly");
}

int main() {
  CheckLayoutGrid();
  CheckNarrowDegradation();
  CheckTimeFormatting();
  CheckVolumeMath();
  CheckWheelAccumulator();
  return failures ? 1 : 0;
}
