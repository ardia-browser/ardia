#pragma once
namespace gfx {
class Size {
 public:
  Size() = default;
  Size(int w, int h) : w_(w), h_(h) {}
  int width() const { return w_; }
  int height() const { return h_; }
 private:
  int w_ = 0;
  int h_ = 0;
};
}
