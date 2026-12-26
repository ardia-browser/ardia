#pragma once
#include <cstdint>
namespace base {
class Time {
 public:
  Time() = default;
  explicit Time(int64_t ms) : ms_(ms) {}
  bool is_null() const { return ms_ == 0; }
  int64_t InMillisecondsSinceUnixEpoch() const { return ms_; }

 private:
  int64_t ms_ = 0;
};
}
