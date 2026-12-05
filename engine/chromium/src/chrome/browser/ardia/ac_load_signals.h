// Copyright 2026 Ardia. Apache-2.0.

#ifndef CHROME_BROWSER_ARDIA_AC_LOAD_SIGNALS_H_
#define CHROME_BROWSER_ARDIA_AC_LOAD_SIGNALS_H_

#include <optional>
#include <utility>

namespace ardia {

class LoadSignals {
 public:
  bool NoteLoadingUi(bool shows_loading_ui) {
    if (shows_loading_ui == shows_loading_ui_) {
      return false;
    }
    shows_loading_ui_ = shows_loading_ui;
    progress_.reset();
    return true;
  }

  bool NoteProgress(double progress) {
    if (!shows_loading_ui_ || progress_ == progress) {
      return false;
    }
    progress_ = progress;
    return true;
  }

  bool NoteHistory(bool can_go_back, bool can_go_forward) {
    const std::pair<bool, bool> history{can_go_back, can_go_forward};
    if (history_ == history) {
      return false;
    }
    history_ = history;
    return true;
  }

  bool shows_loading_ui() const { return shows_loading_ui_; }

 private:
  bool shows_loading_ui_ = false;
  std::optional<double> progress_;
  std::optional<std::pair<bool, bool>> history_;
};

}

#endif
