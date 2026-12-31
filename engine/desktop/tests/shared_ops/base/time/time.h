#pragma once
namespace base {
inline double g_test_now_ms = 1700000000000.0;
inline double g_test_ticks_s = 100.0;
struct TimeDelta {
  double s = 0;
  bool max_val = false;
  static TimeDelta Max() { return TimeDelta{0.0, true}; }
  double InSecondsF() const { return s; }
  bool is_max() const { return max_val; }
  bool is_zero() const { return !max_val && s == 0.0; }
};
struct Time {
  double ms = 0;
  static Time Now() { return Time{g_test_now_ms}; }
  double InMillisecondsFSinceUnixEpoch() const { return ms; }
};
struct TimeTicks {
  double s = 0;
  static TimeTicks Now() { return TimeTicks{g_test_ticks_s}; }
};
inline TimeDelta Seconds(double s) { return TimeDelta{s, false}; }
constexpr TimeDelta Milliseconds(double ms) { return TimeDelta{ms / 1000.0, false}; }
}
