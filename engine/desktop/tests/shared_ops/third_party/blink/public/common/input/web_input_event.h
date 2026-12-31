#pragma once
namespace blink {
class WebInputEvent {
 public:
  enum class Type { kRawKeyDown };
  static constexpr int kKeyModifiers = 1;
  Type GetType() const { return Type::kRawKeyDown; }
  int GetModifiers() const { return 0; }
};
}
