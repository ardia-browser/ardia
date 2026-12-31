#pragma once
#include <cstdint>
using SkColor = uint32_t;
inline int SkColorGetR(SkColor c) { return (c >> 16) & 0xFF; }
inline int SkColorGetG(SkColor c) { return (c >> 8) & 0xFF; }
inline int SkColorGetB(SkColor c) { return c & 0xFF; }
