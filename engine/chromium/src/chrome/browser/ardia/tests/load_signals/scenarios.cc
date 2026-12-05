#include <cstdio>

#include "chrome/browser/ardia/ac_load_signals.h"

namespace {

int failures = 0;

void Expect(bool ok, const char* what) {
  if (!ok) {
    std::printf("FAIL %s\n", what);
    ++failures;
  }
}

struct Sent {
  int loading = 0;
  int progress = 0;
  int history = 0;
};

struct Tab {
  ardia::LoadSignals signals;
  Sent sent;

  void Loading(bool shows_loading_ui) {
    if (signals.NoteLoadingUi(shows_loading_ui)) {
      ++sent.loading;
    }
  }

  void Progress(bool shows_loading_ui, double progress) {
    Loading(shows_loading_ui);
    if (signals.NoteProgress(progress)) {
      ++sent.progress;
    }
  }

  void Committed(bool main_frame, bool can_go_back, bool can_go_forward) {
    if (signals.NoteHistory(can_go_back, can_go_forward) || main_frame) {
      ++sent.history;
    }
  }
};

void SubframeLoadsStayQuiet() {
  Tab tab;
  for (int run = 0; run < 240; ++run) {
    tab.Loading(false);
    tab.Progress(false, 0.1);
    tab.Progress(false, 0.6);
    tab.Committed(false, false, false);
    tab.Loading(false);
  }
  Expect(tab.sent.loading == 0, "subframe loads never toggle the tab's loading UI");
  Expect(tab.sent.progress == 0, "subframe loads never move the load fill");
  Expect(tab.sent.history == 1, "subframe commits report history only when it first becomes known");
  Expect(!tab.signals.shows_loading_ui(), "the tab is idle after the subframe runs");
}

void TopFrameLoadsStillShow() {
  Tab tab;
  tab.Loading(true);
  tab.Progress(true, 0.1);
  tab.Progress(true, 0.1);
  tab.Progress(true, 0.5);
  tab.Committed(true, true, false);
  tab.Progress(true, 0.5);
  tab.Progress(true, 1.0);
  tab.Loading(false);
  Expect(tab.sent.loading == 2, "a top-frame load starts and stops the loading UI once each");
  Expect(tab.sent.progress == 3, "identical progress repeats coalesce");
  Expect(tab.sent.history == 1, "the top-frame commit reports history");
  tab.Progress(false, 0.0);
  Expect(tab.sent.progress == 3, "progress after the stop is dropped");
}

void ProgressRestartsWithEachLoad() {
  Tab tab;
  tab.Loading(true);
  tab.Progress(true, 1.0);
  tab.Loading(false);
  tab.Loading(true);
  tab.Progress(true, 1.0);
  Expect(tab.sent.progress == 2, "a new load reports its progress even when it matches the last load's");
}

void SubframeLoadPromotedByTopFrameNavigation() {
  Tab tab;
  tab.Loading(false);
  tab.Progress(false, 0.3);
  tab.Progress(true, 0.3);
  Expect(tab.sent.loading == 1, "a top-frame navigation during a subframe load shows the loading UI");
  Expect(tab.sent.progress == 1, "its progress shows once the loading UI does");
  tab.Loading(false);
  Expect(tab.sent.loading == 2, "the top frame finishing hides the loading UI while subframes still load");
}

void HistoryFollowsRealChanges() {
  Tab tab;
  tab.Committed(true, false, false);
  tab.Committed(false, false, false);
  tab.Committed(false, true, false);
  tab.Committed(false, true, false);
  tab.Committed(true, true, false);
  tab.Committed(false, false, true);
  Expect(tab.sent.history == 4, "history reports every top-frame commit and every subframe change, never repeats");
}

}

int main() {
  SubframeLoadsStayQuiet();
  TopFrameLoadsStillShow();
  ProgressRestartsWithEachLoad();
  SubframeLoadPromotedByTopFrameNavigation();
  HistoryFollowsRealChanges();
  if (failures) {
    return 1;
  }
  std::printf("load signals scenarios passed\n");
  return 0;
}
