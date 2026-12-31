#pragma once
#include <cstdint>
#include <vector>
#include "base/memory/ref_counted_memory.h"
namespace gfx {
class Image {
 public:
  std::vector<uint8_t> png_bytes;
  bool IsEmpty() const { return png_bytes.empty(); }
  scoped_refptr<base::RefCountedMemory> As1xPNGBytes() const {
    if (png_bytes.empty()) return nullptr;
    auto mem = base::MakeRefCounted<base::RefCountedMemory>();
    mem->bytes = png_bytes;
    return mem;
  }
};
}
