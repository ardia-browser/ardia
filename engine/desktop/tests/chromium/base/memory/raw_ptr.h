#pragma once
#include <type_traits>
#include <utility>

struct DisableDanglingPtrDetection {};

namespace base {
template <typename T, typename Traits = void>
class raw_ptr {
 public:
  raw_ptr() = default;
  raw_ptr(T* pointer) : pointer_(pointer) {}
  raw_ptr& operator=(T* pointer) {
    pointer_ = pointer;
    return *this;
  }
  T* get() const { return pointer_; }
  T* operator->() const { return pointer_; }
  T& operator*() const { return *pointer_; }
  explicit operator bool() const { return pointer_ != nullptr; }
  operator T*() const { return pointer_; }
  friend bool operator==(const raw_ptr& a, const raw_ptr& b) { return a.pointer_ == b.pointer_; }
  friend bool operator==(const raw_ptr& a, T* b) { return a.pointer_ == b; }

 private:
  T* pointer_ = nullptr;
};
}
using base::raw_ptr;

template <typename T, typename Traits, template <class> class TQual, template <class> class UQual>
struct std::basic_common_reference<raw_ptr<T, Traits>, T*, TQual, UQual> {
  using type = T*;
};
template <typename T, typename Traits, template <class> class TQual, template <class> class UQual>
struct std::basic_common_reference<T*, raw_ptr<T, Traits>, TQual, UQual> {
  using type = T*;
};
