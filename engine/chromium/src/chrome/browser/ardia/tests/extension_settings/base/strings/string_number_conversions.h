#pragma once
#include <cstdint>
#include <string>
namespace base {
inline std::string NumberToString(int64_t value) { return std::to_string(value); }
}
