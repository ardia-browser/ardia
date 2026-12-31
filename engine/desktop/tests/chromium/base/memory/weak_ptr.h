#pragma once
#include <cassert>
#include <concepts>
#include <cstddef>
#include <memory>
#include <utility>

namespace base {

template <typename T>
class WeakPtr {
 public:
  WeakPtr() = default;
  WeakPtr(std::nullptr_t) {}
  WeakPtr(T* target, std::shared_ptr<bool> alive) : target_(target), alive_(std::move(alive)) {}
  template <typename U>
    requires std::convertible_to<U*, T*>
  WeakPtr(const WeakPtr<U>& other) : target_(other.target_), alive_(other.alive_) {}
  T* get() const { return alive_ && *alive_ ? target_ : nullptr; }
  T* operator->() const {
    assert(get());
    return get();
  }
  T& operator*() const { return *operator->(); }
  explicit operator bool() const { return get() != nullptr; }
  void reset() { *this = WeakPtr(); }

 private:
  template <typename U>
  friend class WeakPtr;
  T* target_ = nullptr;
  std::shared_ptr<bool> alive_;
};

template <typename T>
class WeakPtrFactory {
 public:
  explicit WeakPtrFactory(T* target) : target_(target) {}
  ~WeakPtrFactory() { *alive_ = false; }
  WeakPtr<T> GetWeakPtr() { return WeakPtr<T>(target_, alive_); }
  void InvalidateWeakPtrs() {
    *alive_ = false;
    alive_ = std::make_shared<bool>(true);
  }

 private:
  T* target_;
  std::shared_ptr<bool> alive_ = std::make_shared<bool>(true);
};

}
