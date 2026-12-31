#pragma once
#include <cassert>
#include "content/public/browser/render_process_host.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/mojom/input/input_event_result.mojom-shared.h"
namespace content {
class RenderWidgetHostView;
class RenderWidgetHostObserver;
class RenderWidgetHost {
 public:
  class InputEventObserver {
   public:
    virtual ~InputEventObserver() = default;
    virtual void OnInputEventAck(const RenderWidgetHost&, blink::mojom::InputEventResultSource,
                                 blink::mojom::InputEventResultState, const blink::WebInputEvent&) {}
  };
  static inline RenderWidgetHost* live = nullptr;
  static RenderWidgetHost* FromID(int, int id) { return live && live->id == id ? live : nullptr; }
  int id = 1;
  bool hung = true;
  bool IsCurrentlyUnresponsive() const { return hung; }
  RenderWidgetHostView* view = nullptr;
  RenderWidgetHostView* GetView() const { return view; }
  RenderProcessHost* GetProcess() { return &proc_; }
  int GetRoutingID() const { return id; }
  void AddInputEventObserver(InputEventObserver*) {}
  void RemoveInputEventObserver(InputEventObserver*) {}
  RenderWidgetHostObserver* observer = nullptr;
  void AddObserver(RenderWidgetHostObserver* next) { assert(!observer); observer = next; }
  void RemoveObserver(RenderWidgetHostObserver* prev) { assert(observer == prev); observer = nullptr; }
  RenderProcessHost proc_;
};
}
