#pragma once
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>
#include "base/containers/span.h"
namespace base {
class Pickle {
 public:
  Pickle() = default;
  static Pickle WithUnownedBuffer(span<const uint8_t> bytes) {
    Pickle p;
    p.data_.assign(bytes.data(), bytes.data() + bytes.size());
    return p;
  }
  void WriteInt(int v) {
    const uint8_t* p = reinterpret_cast<const uint8_t*>(&v);
    data_.insert(data_.end(), p, p + sizeof(v));
  }
  void WriteString(const std::string& s) {
    WriteInt(static_cast<int>(s.size()));
    data_.insert(data_.end(), s.begin(), s.end());
  }
  span<const uint8_t> AsBytes() const { return span<const uint8_t>(data_.data(), data_.size()); }
  const std::vector<uint8_t>& data() const { return data_; }
 private:
  std::vector<uint8_t> data_;
};
class PickleIterator {
 public:
  explicit PickleIterator(const Pickle& pickle) : data_(pickle.data()) {}
  bool ReadInt(int* out) {
    if (offset_ + sizeof(int) > data_.size()) return false;
    std::memcpy(out, data_.data() + offset_, sizeof(int));
    offset_ += sizeof(int);
    return true;
  }
  bool ReadString(std::string* out) {
    int len = 0;
    if (!ReadInt(&len) || len < 0 || offset_ + static_cast<size_t>(len) > data_.size()) return false;
    out->assign(reinterpret_cast<const char*>(data_.data() + offset_), static_cast<size_t>(len));
    offset_ += static_cast<size_t>(len);
    return true;
  }
 private:
  const std::vector<uint8_t>& data_;
  size_t offset_ = 0;
};
}
