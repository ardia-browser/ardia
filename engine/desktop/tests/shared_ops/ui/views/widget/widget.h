#pragma once
namespace views {
class Widget {
 public:
  static Widget* GetWidgetForNativeWindow(Widget* window) { return window; }
  bool IsClosed() const { return false; }
  void Activate() { ++activations; }
  int activations = 0;
};
}
