#pragma once
#include <memory>
#include <tuple>
#include <utility>
#include "base/functional/callback.h"

namespace base {

class ScopedClosureRunner {
 public:
  ScopedClosureRunner() = default;
  explicit ScopedClosureRunner(OnceClosure closure) : closure_(std::move(closure)) {}
  ScopedClosureRunner(ScopedClosureRunner&&) noexcept = default;
  ScopedClosureRunner& operator=(ScopedClosureRunner&& other) noexcept {
    if (this != &other) {
      RunAndReset();
      closure_ = std::move(other.closure_);
    }
    return *this;
  }
  ~ScopedClosureRunner() { RunAndReset(); }
  explicit operator bool() const { return static_cast<bool>(closure_); }
  void RunAndReset() {
    if (closure_) std::move(closure_).Run();
  }
  OnceClosure Release() { return std::move(closure_); }
  void ReplaceClosure(OnceClosure closure) { closure_ = std::move(closure); }

 private:
  OnceClosure closure_;
};

template <typename... Args>
std::pair<OnceCallback<void(Args...)>, OnceCallback<void(Args...)>> SplitOnceCallback(OnceCallback<void(Args...)> callback) {
  auto shared = std::make_shared<OnceCallback<void(Args...)>>(std::move(callback));
  auto run = [shared](Args... args) {
    if (*shared) std::move(*shared).Run(std::forward<Args>(args)...);
  };
  return {run, run};
}

struct DoNothing {
  template <typename... Args>
  void operator()(Args&&...) const {}
};
template <typename Signature>
DoNothing DoNothingAs() {
  return {};
}
template <typename... Args>
OnceClosure DoNothingWithBoundArgs(Args&&... args) {
  return [held = std::make_tuple(std::forward<Args>(args)...)] {};
}

}
