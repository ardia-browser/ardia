#pragma once
namespace mojo {
template <typename T>
class PendingRemote {
 public:
  PendingRemote() = default;
  explicit PendingRemote(T* impl) : impl_(impl) {}
  T* impl() const { return impl_; }
 private:
  T* impl_ = nullptr;
};
template <typename T>
class Receiver {
 public:
  explicit Receiver(T* impl) : impl_(impl) {}
  bool is_bound() const { return bound_; }
  void reset() { bound_ = false; }
  PendingRemote<T> BindNewPipeAndPassRemote() {
    bound_ = true;
    return PendingRemote<T>(impl_);
  }
 private:
  T* impl_ = nullptr;
  bool bound_ = false;
};
}
