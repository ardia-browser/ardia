#pragma once
namespace content {
struct ChildProcessId {
  int value = 0;
  int GetUnsafeValue() const { return value; }
};
struct GlobalRenderFrameHostId {
  bool operator==(const GlobalRenderFrameHostId& other) const {
    return child_id.value == other.child_id.value && frame_routing_id == other.frame_routing_id;
  }
  ChildProcessId child_id;
  int frame_routing_id = 0;
};
}
