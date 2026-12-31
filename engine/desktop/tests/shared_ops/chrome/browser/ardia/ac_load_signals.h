#pragma once
#include <optional>
namespace ardia {
class LoadSignals {
 public:
  struct ProgressStep {
    std::optional<double> progress;
    bool progress_before_loading = false;
    bool loading_changed = false;
  };
  bool shows_loading_ui() const { return shows_loading_ui_; }
  void NoteLoadingUi(bool shows) { shows_loading_ui_ = shows; }
  bool NoteHistory(bool, bool) { return false; }
  ProgressStep NoteProgressTick(double, bool) { return {}; }
 private:
  bool shows_loading_ui_ = false;
};
}
