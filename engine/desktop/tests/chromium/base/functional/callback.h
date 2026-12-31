#pragma once
#include <cstddef>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <memory>
#include <type_traits>
#include <utility>

namespace base {

template <typename Signature>
class OnceCallback;
template <typename R, typename... Args>
class OnceCallback<R(Args...)> {
 public:
  OnceCallback() = default;
  OnceCallback(std::nullptr_t) {}
  template <typename F>
    requires(!std::is_same_v<std::decay_t<F>, OnceCallback> && std::is_invocable_r_v<R, std::decay_t<F>&, Args...>)
  OnceCallback(F&& function) : call_(std::make_unique<Holder<std::decay_t<F>>>(std::forward<F>(function))) {}
  OnceCallback(OnceCallback&&) noexcept = default;
  OnceCallback& operator=(OnceCallback&&) noexcept = default;
  explicit operator bool() const { return call_ != nullptr; }
  bool is_null() const { return !call_; }
  void Reset() { call_.reset(); }
  R Run(Args... args) && {
    if (!call_) {
      std::fputs("OnceCallback::Run on an empty or already run callback\n", stderr);
      std::abort();
    }
    auto call = std::move(call_);
    return call->Call(std::forward<Args>(args)...);
  }

 private:
  struct Callable {
    virtual ~Callable() = default;
    virtual R Call(Args... args) = 0;
  };
  template <typename F>
  struct Holder : Callable {
    template <typename G>
    explicit Holder(G&& function) : function(std::forward<G>(function)) {}
    R Call(Args... args) override { return std::invoke(function, std::forward<Args>(args)...); }
    F function;
  };
  std::unique_ptr<Callable> call_;
};

template <typename Signature>
class RepeatingCallback;
template <typename R, typename... Args>
class RepeatingCallback<R(Args...)> {
 public:
  RepeatingCallback() = default;
  RepeatingCallback(std::nullptr_t) {}
  template <typename F>
    requires(!std::is_same_v<std::decay_t<F>, RepeatingCallback> && std::is_invocable_r_v<R, std::decay_t<F>&, Args...>)
  RepeatingCallback(F&& function)
      : call_(std::make_shared<std::function<R(Args...)>>(std::forward<F>(function))) {}
  explicit operator bool() const { return call_ != nullptr; }
  bool is_null() const { return !call_; }
  void Reset() { call_.reset(); }
  R Run(Args... args) const { return (*call_)(std::forward<Args>(args)...); }

 private:
  std::shared_ptr<std::function<R(Args...)>> call_;
};

using OnceClosure = OnceCallback<void()>;
using RepeatingClosure = RepeatingCallback<void()>;
inline std::nullptr_t NullCallback() { return nullptr; }

}
