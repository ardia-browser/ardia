#pragma once
#include <functional>
#include "base/location.h"
#include "base/time/time.h"
namespace base {
class OneShotTimer {
 public:
  static inline std::function<void()> task;
  static inline double delay = 0;
  template <typename T>
  void Start(Location, TimeDelta after, T* receiver, void (T::*method)()) {
    delay = after.InSecondsF();
    task = [this, receiver, method] { running_ = false; (receiver->*method)(); };
    running_ = true;
  }
  bool IsRunning() const { return running_; }
  void Stop() { if (running_) task = nullptr; running_ = false; }
  static bool Fire() {
    if (!task) return false;
    std::exchange(task, nullptr)();
    return true;
  }
 private:
  bool running_ = false;
};
}
