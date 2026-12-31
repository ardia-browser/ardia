#pragma once
namespace content {
class RenderWidgetHost;
class RenderWidgetHostObserver {
 public:
  virtual ~RenderWidgetHostObserver() = default;
  virtual void RenderWidgetHostDestroyed(RenderWidgetHost*) {}
};
}
