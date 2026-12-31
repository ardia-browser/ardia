#pragma once
namespace base {
class CallbackListSubscription {
 public:
  explicit operator bool() const { return false; }
};
}
