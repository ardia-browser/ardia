#ifndef ARDIA_LINUX_AC_LINUX_HIDDEN_TAB_REPORT_H_
#define ARDIA_LINUX_AC_LINUX_HIDDEN_TAB_REPORT_H_

#include <optional>

namespace ardiacore::linux_app {

class HiddenTabReport {
 public:
  std::optional<bool> Change(bool hidden) {
    if (hidden == reported_hidden_) {
      return std::nullopt;
    }
    reported_hidden_ = hidden;
    return hidden;
  }

  void Continue(const HiddenTabReport& earlier) {
    reported_hidden_ = earlier.reported_hidden_;
  }

  bool reported_hidden() const { return reported_hidden_; }

 private:
  bool reported_hidden_ = false;
};

}

#endif
