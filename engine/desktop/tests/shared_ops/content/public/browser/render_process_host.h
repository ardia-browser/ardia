#pragma once
namespace content {
class RenderProcessHost {
 public:
  int GetDeprecatedID() const { return 1; }
  bool IsInitializedAndNotDead() const { return true; }
  void Shutdown(int) { ++shutdowns; }
  int shutdowns = 0;
};
}
