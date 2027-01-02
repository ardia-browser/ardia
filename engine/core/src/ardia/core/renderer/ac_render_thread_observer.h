#ifndef ARDIA_CORE_RENDERER_AC_RENDER_THREAD_OBSERVER_H_
#define ARDIA_CORE_RENDERER_AC_RENDER_THREAD_OBSERVER_H_

#include <malloc/malloc.h>
#include <stddef.h>

#include <atomic>
#include <string>
#include <utility>

#include "ardia/core/mojom/ardiacore.mojom.h"
#include "base/functional/bind.h"
#include "base/location.h"
#include "base/memory/discardable_memory_allocator.h"
#include "base/no_destructor.h"
#include "base/task/task_traits.h"
#include "base/task/thread_pool.h"
#include "base/time/time.h"
#include "content/public/renderer/render_frame.h"
#include "content/public/renderer/render_frame_visitor.h"
#include "content/public/renderer/render_thread_observer.h"
#include "mojo/public/cpp/bindings/associated_receiver_set.h"
#include "partition_alloc/buildflags.h"
#include "third_party/blink/public/common/associated_interfaces/associated_interface_registry.h"
#include "third_party/blink/public/web/web_script_source.h"
#include "third_party/skia/include/core/SkGraphics.h"
#include "url/gurl.h"

#if PA_BUILDFLAG(USE_PARTITION_ALLOC)
#include "partition_alloc/memory_reclaimer.h"
#endif

namespace ardiacore {

class ACRenderThreadObserver : public content::RenderThreadObserver,
                               public mojom::ACRendererConfig {
 public:
  void RegisterMojoInterfaces(
      blink::AssociatedInterfaceRegistry* associated_interfaces) override {
    associated_interfaces->AddInterface<mojom::ACRendererConfig>(
        base::BindRepeating(&ACRenderThreadObserver::Bind,
                            base::Unretained(this)));
  }
  void UnregisterMojoInterfaces(
      blink::AssociatedInterfaceRegistry* associated_interfaces) override {
    associated_interfaces->RemoveInterface(mojom::ACRendererConfig::Name_);
  }

  static const blink::WebScriptSource& PageScript() {
    return ScriptSource();
  }

  void SetPageScript(const std::string& script) override {
    ScriptSource().code = blink::WebString::FromUtf8(script);
  }

  static void CancelPendingTrim() {
    auto phase = trim_.load();
    while (phase == Trim::kQueued || phase == Trim::kReclaiming) {
      if (trim_.compare_exchange_strong(phase, Trim::kCancelled)) {
        return;
      }
    }
  }

  void ReleaseFreeDiscardableMemory() override {
    if (trim_.load() != Trim::kIdle) {
      return;
    }
    VisibilityCheck visibility;
    content::RenderFrame::ForEach(&visibility);
    if (visibility.visible) {
      return;
    }
    trim_.store(Trim::kQueued);
    SkGraphics::PurgeResourceCache();
    if (base::DiscardableMemoryAllocator::HasInstance()) {
      base::DiscardableMemoryAllocator::GetInstance()->ReleaseFreeMemory();
    }
    constexpr auto kTabSwitchGrace = base::Milliseconds(250);
    if (!base::ThreadPool::PostDelayedTask(
            FROM_HERE,
            {base::TaskPriority::BEST_EFFORT,
             base::TaskShutdownBehavior::SKIP_ON_SHUTDOWN},
            base::BindOnce(&ACRenderThreadObserver::TrimAllocatorMemory),
            kTabSwitchGrace)) {
      trim_.store(Trim::kIdle);
    }
  }

 private:
  struct VisibilityCheck : content::RenderFrameVisitor {
    bool Visit(content::RenderFrame* frame) override {
      visible = !frame->IsHidden();
      return !visible;
    }
    bool visible = false;
  };

  enum class Trim { kIdle, kQueued, kReclaiming, kRelieving, kCancelled };
  inline static std::atomic<Trim> trim_{Trim::kIdle};

  static void TrimAllocatorMemory() {
    auto expected = Trim::kQueued;
#if PA_BUILDFLAG(USE_PARTITION_ALLOC)
    auto* reclaimer = ::partition_alloc::MemoryReclaimer::Instance();
    if (trim_.compare_exchange_strong(expected, Trim::kReclaiming)) {
      reclaimer->ReclaimFast();
    }
    expected = Trim::kReclaiming;
#endif
    if (trim_.compare_exchange_strong(expected, Trim::kRelieving)) {
      constexpr size_t kPressureReliefGoal = 16u << 20;
      malloc_zone_pressure_relief(nullptr, kPressureReliefGoal);
    }
    trim_.store(Trim::kIdle);
  }

  static blink::WebScriptSource& ScriptSource() {
    static base::NoDestructor<blink::WebScriptSource> script(
        blink::WebString(), blink::WebURL(GURL("ardia://page-script")));
    return *script;
  }

  void Bind(mojo::PendingAssociatedReceiver<mojom::ACRendererConfig> receiver) {
    receivers_.Add(this, std::move(receiver));
  }

  mojo::AssociatedReceiverSet<mojom::ACRendererConfig> receivers_;
};

}

#endif
