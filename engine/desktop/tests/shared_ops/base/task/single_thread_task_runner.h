#pragma once
#include <vector>
#include "base/functional/callback.h"
#include "base/location.h"
#include "base/memory/scoped_refptr.h"
#include "base/time/time.h"
namespace base {
class SingleThreadTaskRunner {
 public:
  static SingleThreadTaskRunner* GetCurrentDefault() {
    static SingleThreadTaskRunner runner;
    return &runner;
  }
  bool PostTask(Location, OnceClosure task) {
    tasks_.push_back(std::move(task));
    return true;
  }
  bool PostDelayedTask(Location, OnceClosure task, TimeDelta) {
    delayed_.push_back(std::move(task));
    return true;
  }
  void RunImmediate() {
    while (!tasks_.empty()) {
      auto batch = std::move(tasks_);
      tasks_.clear();
      for (auto& task : batch) {
        if (task) std::move(task).Run();
      }
    }
  }
  bool RunNextDelayed() {
    if (delayed_.empty()) return false;
    auto task = std::move(delayed_.front());
    delayed_.erase(delayed_.begin());
    if (task) std::move(task).Run();
    return true;
  }
  void RunAll() {
    while (!tasks_.empty() || !delayed_.empty()) {
      RunImmediate();
      if (!delayed_.empty()) {
        auto batch = std::move(delayed_);
        delayed_.clear();
        for (auto& task : batch) {
          if (task) std::move(task).Run();
        }
      }
    }
  }
  size_t pending() const { return tasks_.size() + delayed_.size(); }
  void Clear() {
    tasks_.clear();
    delayed_.clear();
  }
 private:
  std::vector<OnceClosure> tasks_;
  std::vector<OnceClosure> delayed_;
};
}
