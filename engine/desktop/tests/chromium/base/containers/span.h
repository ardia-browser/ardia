#pragma once
#include <cstdint>
#include <string_view>
#include <vector>

namespace base {

template <typename T>
class span {
 public:
  span() = default;
  span(const T* p, size_t n) : p_(p), n_(n) {}
  template <typename Container>
    requires requires(const Container& held) { static_cast<const T*>(held.data()); }
  span(const Container& held) : p_(held.data()), n_(held.size()) {}
  const T* data() const { return p_; }
  size_t size() const { return n_; }
  const T& operator[](size_t i) const { return p_[i]; }
 private:
  const T* p_ = nullptr;
  size_t n_ = 0;
};

inline std::string_view as_string_view(span<const uint8_t> s) {
  return std::string_view(reinterpret_cast<const char*>(s.data()), s.size());
}

inline span<const uint8_t> as_byte_span(std::string_view s) {
  return span<const uint8_t>(reinterpret_cast<const uint8_t*>(s.data()), s.size());
}

}
