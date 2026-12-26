from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
PATCH = REPO / 'engine/patches/chromium-linux-unshown-windows-keep-dialog-clicks.patch'

UPSTREAM = r"""
    return;
  }
  widget_observations_.AddObservation(&widget);
}

void WidgetStationarityMonitor::OnWidgetBoundsChanged(
    Widget* widget,
    const gfx::Rect& new_bounds) {
  NotifyStationaryStateChanged();
}

void WidgetStationarityMonitor::OnWidgetDestroying(Widget* widget) {
  widget_observations_.RemoveObservation(widget);
  NotifyStationaryStateChanged();
}

base::CallbackListSubscription
WidgetStationarityMonitor::RegisterStationarityChangedCallback(
    base::PassKey<InputEventActivationProtector>,
"""

FIXTURE = r"""
#include <cassert>
#include <set>

namespace gfx { struct Rect {}; }
struct Widget {
  bool visible = false;
  bool IsVisible() const { return visible; }
};
struct Observations {
  std::set<Widget*> sources;
  bool IsObservingSource(Widget* widget) const { return sources.contains(widget); }
  void AddObservation(Widget* widget) { sources.insert(widget); }
  void RemoveObservation(Widget* widget) { sources.erase(widget); }
};
struct WidgetStationarityMonitor {
  void TrackWidget(Widget& widget);
  void OnWidgetBoundsChanged(Widget* widget, const gfx::Rect& new_bounds);
  void OnWidgetDestroying(Widget* widget);
  void OnWidgetVisibilityChanged(Widget* widget, bool visible);
  void NotifyStationaryStateChanged() { ++waits; }
  int waits = 0;
  std::set<Widget*> never_shown_widgets_;
  Observations widget_observations_;
};

void WidgetStationarityMonitor::TrackWidget(Widget& widget) {
  if (widget_observations_.IsObservingSource(&widget)) {
@CODE@

int main() {
  WidgetStationarityMonitor monitor;
  Widget unshown;
  monitor.TrackWidget(unshown);
  monitor.OnWidgetBoundsChanged(&unshown, {});
  monitor.OnWidgetVisibilityChanged(&unshown, false);
  monitor.OnWidgetDestroying(&unshown);
  assert(monitor.waits == 0);

  Widget page;
  monitor.TrackWidget(page);
  monitor.OnWidgetVisibilityChanged(&page, true);
  assert(monitor.waits == 1);
  monitor.OnWidgetBoundsChanged(&page, {});
  assert(monitor.waits == 2);
  monitor.OnWidgetVisibilityChanged(&page, false);
  monitor.OnWidgetDestroying(&page);
  assert(monitor.waits == 3);

  Widget shown{true};
  monitor.TrackWidget(shown);
  monitor.OnWidgetBoundsChanged(&shown, {});
  monitor.OnWidgetDestroying(&shown);
  assert(monitor.waits == 5);
}
"""


def patched():
    section = PATCH.read_text().split('\n+++ b/ui/views/input_protection/widget_stationarity_monitor.cc\n')[1]
    hunk, = re.split(r'^@@[^\n]*\n', section.split('\n--- a/')[0], flags=re.M)[1:]
    lines = [line for line in hunk.split('\n') if line]
    before = ''.join(line[1:] + '\n' for line in lines if line[0] in ' -')
    if before != UPSTREAM.lstrip('\n'):
        raise AssertionError("the patch no longer applies to this test's copy of widget_stationarity_monitor.cc")
    return ''.join(line[1:] + '\n' for line in lines if line[0] in ' +').split('base::CallbackListSubscription')[0]


class UnshownWindowsKeepDialogClicksTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which('clang++') or shutil.which('g++'), 'no C++ compiler')
    def test_only_a_window_that_was_shown_restarts_the_wait(self):
        with tempfile.TemporaryDirectory() as folder:
            source, program = Path(folder) / 'monitor.cc', Path(folder) / 'monitor'
            source.write_text(FIXTURE.replace('@CODE@', patched()))
            compiler = shutil.which('clang++') or shutil.which('g++')
            built = subprocess.run([compiler, '-std=c++20', '-Wall', '-Wextra', '-Werror', '-Wno-unused-parameter',
                                    str(source), '-o', str(program)], capture_output=True, text=True, timeout=120)
            self.assertEqual(built.returncode, 0, built.stderr)
            ran = subprocess.run([str(program)], capture_output=True, text=True, timeout=60)
            self.assertEqual(ran.returncode, 0, ran.stderr)


if __name__ == '__main__':
    unittest.main()
