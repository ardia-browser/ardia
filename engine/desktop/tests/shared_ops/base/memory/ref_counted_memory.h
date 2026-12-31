#pragma once
#include <cstdint>
#include <vector>
#include "base/memory/ref_counted.h"
namespace base {
struct RefCountedMemory : RefCounted<RefCountedMemory> {
  std::vector<uint8_t> bytes;
  const uint8_t* data() const { return bytes.data(); }
  size_t size() const { return bytes.size(); }
};
}
