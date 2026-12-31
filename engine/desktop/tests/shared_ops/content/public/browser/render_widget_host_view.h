#pragma once
namespace content {
class RenderWidgetHostView {
 public:
  bool popup = false;
  bool IsHTMLFormPopup() const { return popup; }
};
}
