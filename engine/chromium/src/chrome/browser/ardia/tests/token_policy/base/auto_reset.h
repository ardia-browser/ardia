#pragma once

namespace base {
template <class T>
class AutoReset {
 public:
  AutoReset(T* slot, T next) : slot_(slot), previous_(*slot) { *slot = next; }
  ~AutoReset() { *slot_ = previous_; }

 private:
  T* slot_;
  T previous_;
};
}
