#pragma once
#include <functional>
#include <tuple>
#include <utility>
#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/weak_ptr.h"

namespace base {

template <typename T>
class UnretainedWrapper {
 public:
  explicit UnretainedWrapper(T* target) : target_(target) {}
  operator T*() const { return target_; }
  T& operator*() const { return *target_; }

 private:
  T* target_;
};
template <typename T>
UnretainedWrapper<T> Unretained(T* target) {
  return UnretainedWrapper<T>(target);
}

namespace internal {
template <typename T>
inline constexpr bool kIsWeak = false;
template <typename T>
inline constexpr bool kIsWeak<WeakPtr<T>> = true;

template <typename F, typename... Args>
decltype(auto) Invoke(F&& function, Args&&... args) {
  if constexpr (requires { std::forward<F>(function).Run(std::forward<Args>(args)...); }) {
    return std::forward<F>(function).Run(std::forward<Args>(args)...);
  } else {
    return std::invoke(std::forward<F>(function), std::forward<Args>(args)...);
  }
}
template <typename F, typename First, typename... Rest>
  requires(std::is_member_function_pointer_v<std::decay_t<F>> && kIsWeak<std::decay_t<First>>)
void Invoke(F&& function, First&& target, Rest&&... rest) {
  if (auto* alive = target.get()) std::invoke(function, alive, std::forward<Rest>(rest)...);
}
}

template <typename F, typename... Bound>
auto BindOnce(F&& function, Bound&&... bound) {
  return [function = std::forward<F>(function), held = std::make_tuple(std::forward<Bound>(bound)...)](
             auto&&... rest) mutable -> decltype(auto) {
    return std::apply(
        [&](auto&... args) -> decltype(auto) {
          return internal::Invoke(std::move(function), std::move(args)..., std::forward<decltype(rest)>(rest)...);
        },
        held);
  };
}
template <typename F, typename... Bound>
auto BindRepeating(F&& function, Bound&&... bound) {
  return [function = std::forward<F>(function), held = std::make_tuple(std::forward<Bound>(bound)...)](
             auto&&... rest) -> decltype(auto) {
    return std::apply(
        [&](const auto&... args) -> decltype(auto) {
          return internal::Invoke(function, args..., std::forward<decltype(rest)>(rest)...);
        },
        held);
  };
}

}
