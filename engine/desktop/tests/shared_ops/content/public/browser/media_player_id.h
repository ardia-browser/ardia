#pragma once
#include "content/public/browser/global_routing_id.h"
namespace content {
struct MediaPlayerId {
  GlobalRenderFrameHostId frame_routing_id;
  int player_id;
  bool operator<(const MediaPlayerId& other) const { return std::tuple(frame_routing_id.child_id.value, frame_routing_id.frame_routing_id, player_id) < std::tuple(other.frame_routing_id.child_id.value, other.frame_routing_id.frame_routing_id, other.player_id); }
};
}
