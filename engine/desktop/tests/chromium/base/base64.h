#pragma once
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>
#include "base/containers/span.h"

namespace base {
inline std::string Base64Encode(span<const uint8_t> input) {
  static constexpr char kTable[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  std::string out;
  for (size_t i = 0; i < input.size(); i += 3) {
    const size_t left = input.size() - i;
    const uint32_t triple = input[i] << 16 | (left > 1 ? input[i + 1] << 8 : 0) | (left > 2 ? input[i + 2] : 0);
    out.push_back(kTable[triple >> 18 & 0x3F]);
    out.push_back(kTable[triple >> 12 & 0x3F]);
    out.push_back(left > 1 ? kTable[triple >> 6 & 0x3F] : '=');
    out.push_back(left > 2 ? kTable[triple & 0x3F] : '=');
  }
  return out;
}
inline std::string Base64Encode(std::string_view input) {
  return Base64Encode(as_byte_span(input));
}
inline std::optional<std::vector<uint8_t>> Base64Decode(std::string_view input) {
  if (input.size() % 4 != 0) return std::nullopt;
  auto val = [](char c) -> int {
    if (c >= 'A' && c <= 'Z') return c - 'A';
    if (c >= 'a' && c <= 'z') return c - 'a' + 26;
    if (c >= '0' && c <= '9') return c - '0' + 52;
    if (c == '+') return 62;
    if (c == '/') return 63;
    return -1;
  };
  std::vector<uint8_t> out;
  for (size_t i = 0; i < input.size(); i += 4) {
    int a = val(input[i]), b = val(input[i + 1]);
    int c = input[i + 2] == '=' ? 0 : val(input[i + 2]);
    int d = input[i + 3] == '=' ? 0 : val(input[i + 3]);
    if (a < 0 || b < 0 || c < 0 || d < 0) return std::nullopt;
    uint32_t triple = (static_cast<uint32_t>(a) << 18) | (static_cast<uint32_t>(b) << 12) |
                      (static_cast<uint32_t>(c) << 6) | static_cast<uint32_t>(d);
    out.push_back(static_cast<uint8_t>((triple >> 16) & 0xFF));
    if (input[i + 2] != '=') out.push_back(static_cast<uint8_t>((triple >> 8) & 0xFF));
    if (input[i + 3] != '=') out.push_back(static_cast<uint8_t>(triple & 0xFF));
  }
  return out;
}
}
