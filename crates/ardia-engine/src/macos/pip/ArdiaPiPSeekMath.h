#pragma once

#include <cmath>

namespace ardia_pip_seek {

constexpr double kClickSlop = 3;

inline double Travel(double dx, double dy) { return std::hypot(dx, dy); }

inline bool IsClick(double travel) { return travel < kClickSlop; }

}
