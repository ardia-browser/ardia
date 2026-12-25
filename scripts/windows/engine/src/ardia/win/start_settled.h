#ifndef ARDIA_WIN_START_SETTLED_H_
#define ARDIA_WIN_START_SETTLED_H_

#include <mutex>

namespace ardia_win {

class StartSettled {
 public:
  template <typename Write>
  void Finish(Write write) {
    std::lock_guard<std::mutex> lock(mutex_);
    written_ = written_ || write();
  }

 private:
  std::mutex mutex_;
  bool written_ = false;
};

}

#endif
