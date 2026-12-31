#pragma once
namespace content {
class RenderFrameHost;
class WeakDocumentPtr {
 public:
  RenderFrameHost* AsRenderFrameHostIfValid() const { return nullptr; }
};
}
