from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
PATCHES = REPO / 'engine/patches'
MONITOR = 'ui/views/input_protection/widget_stationarity_monitor'

RAW_PTR = """
template <class T>
using raw_ptr = T*;
"""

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
@INCLUDES@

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
struct WidgetObserver {
  virtual void OnWidgetVisibilityChanged(Widget*, bool) {}
};
struct WidgetStationarityMonitor : WidgetObserver {
  void TrackWidget(Widget& widget);
  void OnWidgetBoundsChanged(Widget* widget, const gfx::Rect& new_bounds);
  void OnWidgetDestroying(Widget* widget);
@MEMBERS@
  void NotifyStationaryStateChanged() { ++waits; }
  int waits = 0;
  Observations widget_observations_;
};

void WidgetStationarityMonitor::TrackWidget(Widget& widget) {
  if (widget_observations_.IsObservingSource(&widget)) {
@CODE@

enum Action { kTrack, kShow, kHide, kMove, kDestroy, kActions };
struct History {
  bool tracked = false;
  bool counts = false;
};
constexpr int kWindows = 2;
constexpr int kChoices = kWindows * kActions;
constexpr int kSteps = 6;

int Step(WidgetStationarityMonitor& monitor, Widget& widget, History& history, int action) {
  const bool observed = monitor.widget_observations_.IsObservingSource(&widget);
  int restarts = history.counts && (action == kMove || action == kDestroy);
  switch (action) {
    case kTrack:
      monitor.TrackWidget(widget);
      if (!history.tracked) history = {true, widget.visible};
      break;
    case kShow:
      widget.visible = true;
      if (observed) monitor.OnWidgetVisibilityChanged(&widget, true);
      restarts = history.tracked && !history.counts;
      history.counts = history.tracked;
      break;
    case kHide:
      widget.visible = false;
      if (observed) monitor.OnWidgetVisibilityChanged(&widget, false);
      break;
    case kMove:
      if (observed) monitor.OnWidgetBoundsChanged(&widget, {});
      break;
    case kDestroy:
      if (observed) monitor.OnWidgetDestroying(&widget);
      widget = {};
      history = {};
      break;
  }
  return restarts;
}

int main() {
  WidgetStationarityMonitor first;
  Widget unshown;
  first.TrackWidget(unshown);
  first.OnWidgetBoundsChanged(&unshown, {});
  first.OnWidgetDestroying(&unshown);
  assert(first.waits == 0 && "a window that was never shown restarted a dialog's click wait");

  int sequences = 1;
  for (int step = 0; step < kSteps; ++step) sequences *= kChoices;
  for (int sequence = 0; sequence < sequences; ++sequence) {
    WidgetStationarityMonitor monitor;
    Widget widgets[kWindows];
    History histories[kWindows];
    int expected = 0;
    for (int step = 0, rest = sequence; step < kSteps; ++step, rest /= kChoices) {
      const int window = rest % kWindows;
      expected += Step(monitor, widgets[window], histories[window], rest % kChoices / kWindows);
      assert(monitor.waits == expected && "only a window that has been on screen may restart a dialog's click wait");
    }
  }
}
"""


def linux_hunks(path):
    for step in (PATCHES / 'series').read_text().splitlines():
        fields = step.split()
        if len(fields) < 2 or fields[0] != 'chromium' or (fields[2:] and 'linux' not in fields[2].split(',')):
            continue
        patch = (PATCHES / fields[1]).read_text()
        if f'\n+++ b/{path}\n' not in patch:
            continue
        section = patch.split(f'\n+++ b/{path}\n')[1].split('\n--- a/')[0]
        for hunk in re.split(r'^@@[^\n]*\n', section, flags=re.M)[1:]:
            yield fields[1], [line for line in hunk.split('\n') if line]


def linux_monitor():
    code = UPSTREAM.lstrip('\n')
    for name, lines in linux_hunks(MONITOR + '.cc'):
        before = ''.join(line[1:] + '\n' for line in lines if line[0] in ' -')
        if code.count(before) != 1:
            raise AssertionError(f"{name} no longer applies to this test's copy of {MONITOR}.cc")
        code = code.replace(before, ''.join(line[1:] + '\n' for line in lines if line[0] in ' +'))
    return code.split('base::CallbackListSubscription')[0]


def program_source():
    added = [line[1:] for _, lines in linux_hunks(MONITOR + '.h') for line in lines if line[0] == '+']
    includes = '\n'.join(line for line in added if line.startswith('#include'))
    members = '\n'.join(line for line in added if not line.startswith('#include'))
    return FIXTURE.replace('@INCLUDES@', includes).replace('@MEMBERS@', members).replace('@CODE@', linux_monitor())


class UnshownWindowsKeepDialogClicksTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which('clang++') or shutil.which('g++'), 'no C++ compiler')
    def test_every_short_run_of_two_windows_restarts_the_wait_only_once_shown(self):
        with tempfile.TemporaryDirectory() as folder:
            source, program = Path(folder) / 'monitor.cc', Path(folder) / 'monitor'
            source.write_text(program_source())
            stub = Path(folder) / 'base/memory/raw_ptr.h'
            stub.parent.mkdir(parents=True)
            stub.write_text(RAW_PTR)
            compiler = shutil.which('clang++') or shutil.which('g++')
            built = subprocess.run([compiler, '-std=c++20', '-Wall', '-Wextra', '-Werror', '-Wno-unused-parameter',
                                    '-I', folder, str(source), '-o', str(program)], capture_output=True, text=True, timeout=120)
            self.assertEqual(built.returncode, 0, built.stderr)
            ran = subprocess.run([str(program)], capture_output=True, text=True, timeout=60)
            self.assertEqual(ran.returncode, 0, ran.stderr)


if __name__ == '__main__':
    unittest.main()
