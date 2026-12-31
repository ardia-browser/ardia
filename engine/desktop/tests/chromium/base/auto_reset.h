#pragma once
namespace base {
template <typename T>
class AutoReset {
 public:
  AutoReset(T* target, T value) : target_(target), original_(*target) { *target_ = value; }
  AutoReset(AutoReset&& other) noexcept : target_(other.target_), original_(other.original_) { other.target_ = nullptr; }
  ~AutoReset() { if (target_) *target_ = original_; }
 private:
  T* target_;
  T original_;
};
}
