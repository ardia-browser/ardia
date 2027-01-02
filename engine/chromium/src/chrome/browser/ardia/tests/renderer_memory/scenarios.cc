#include "fake_chromium.h"

#include <cstdio>
#include <latch>
#include <utility>

#include "ardia/core/renderer/ac_render_thread_observer.h"
#include "chrome/browser/ardia/ac_memory_mac.h"

namespace {

base::OnceClosure TakeTask() {
  assert(!fake::tasks.empty());
  base::OnceClosure work = std::exchange(fake::tasks.front(), {});
  fake::tasks.erase(fake::tasks.begin());
  return work;
}

void RunWorker(bool discardable) {
  std::vector<std::string> expected_main = {"skia"};
  if (discardable) {
    expected_main.emplace_back("discardable");
  }
  assert(fake::calls == expected_main);
  assert(fake::tasks.size() == 1);
  base::OnceClosure work = TakeTask();
  std::thread worker(std::move(work));
  worker.join();
  std::vector<std::string> expected = expected_main;
#if PA_BUILDFLAG(USE_PARTITION_ALLOC)
  expected.emplace_back("partition_alloc");
#endif
  expected.emplace_back("malloc");
  assert(fake::calls == expected);
  fake::calls.clear();
}

void OnlyIdleRenderersAreAsked() {
  using Priority = base::Process::Priority;
  using Host = content::RenderProcessHost;
  ardiacore::ACRenderThreadObserver observer;
  IPC::ChannelProxy channel{&observer};
  Host host{true, true, 0, Priority::kBestEffort, &channel};
  Host disconnected{true, true, 0, Priority::kBestEffort, nullptr};
  Host::hosts = {&disconnected, &host};
  for (bool live : {false, true}) {
    for (bool ready : {false, true}) {
      for (size_t visible : {size_t{0}, size_t{1}, size_t{2}}) {
        for (auto priority : {Priority::kUserBlocking, Priority::kUserVisible,
                              Priority::kBestEffort}) {
          host = {live, ready, visible, priority, &channel};
          channel.requests = 0;
          ardia::ReleaseUnusedMacRendererMemory();
          const bool eligible =
              live && ready && !visible && priority == Priority::kBestEffort;
          assert(channel.requests == (eligible ? 1 : 0));
          assert(!fake::tasks.empty() == eligible);
          if (eligible) {
            RunWorker(true);
          }
        }
      }
    }
  }
  Host::hosts.clear();
}

void StaleRequestsSkipVisibleFrames() {
  ardiacore::ACRenderThreadObserver observer;
  content::RenderFrame first{true};
  content::RenderFrame second{false};
  content::RenderFrame::frames = {&first, &second};
  observer.ReleaseFreeDiscardableMemory();
  assert(fake::calls.empty() && fake::tasks.empty());
  second.hidden = true;
  observer.ReleaseFreeDiscardableMemory();
  observer.ReleaseFreeDiscardableMemory();
  RunWorker(true);
  content::RenderFrame::frames.clear();
}

void FailedPostReleasesReservation() {
  ardiacore::ACRenderThreadObserver observer;
  fake::accept_tasks = false;
  observer.ReleaseFreeDiscardableMemory();
  assert(fake::tasks.empty());
  fake::calls.clear();
  fake::accept_tasks = true;
  observer.ReleaseFreeDiscardableMemory();
  RunWorker(false);
}

enum class Pause { kQueued, kBeforeClaim, kReclaim, kRelief };

void CheckInterleaving(Pause pause, bool cancel, bool repeat) {
  using Observer = ardiacore::ACRenderThreadObserver;
  Observer observer;
  std::latch started(1);
  std::latch resume(1);
  auto block = [&] {
    started.count_down();
    resume.wait();
  };
  observer.ReleaseFreeDiscardableMemory();
  assert(fake::calls == std::vector<std::string>{"skia"});
  fake::calls.clear();
  auto task = TakeTask();
  if (pause == Pause::kBeforeClaim) {
    fake::before_reclaim = block;
  } else if (pause == Pause::kReclaim || pause == Pause::kRelief) {
    fake::during_reclaim = block;
    fake::pause_at = pause == Pause::kReclaim ? "partition_alloc" : "malloc";
  }
  std::thread worker([&] {
    if (pause == Pause::kQueued) {
      block();
    }
    task();
  });
  started.wait();
  if (cancel) {
    Observer::CancelPendingTrim();
    Observer::CancelPendingTrim();
  }
  if (repeat) {
    observer.ReleaseFreeDiscardableMemory();
  }
  resume.count_down();
  worker.join();
  assert(fake::tasks.empty());
  std::vector<std::string> expected;
#if PA_BUILDFLAG(USE_PARTITION_ALLOC)
  if (!cancel || pause == Pause::kReclaim || pause == Pause::kRelief) {
    expected.emplace_back("partition_alloc");
  }
#endif
  if (!cancel || pause == Pause::kRelief) {
    expected.emplace_back("malloc");
  }
  assert(fake::calls == expected);
  fake::calls.clear();
  observer.ReleaseFreeDiscardableMemory();
  RunWorker(false);
}

}

int main() {
  OnlyIdleRenderersAreAsked();
  StaleRequestsSkipVisibleFrames();
  base::DiscardableMemoryAllocator::available = false;
  FailedPostReleasesReservation();
  for (bool cancel : {false, true}) {
    for (bool repeat : {false, true}) {
      CheckInterleaving(Pause::kQueued, cancel, repeat);
#if PA_BUILDFLAG(USE_PARTITION_ALLOC)
      CheckInterleaving(Pause::kBeforeClaim, cancel, repeat);
      CheckInterleaving(Pause::kReclaim, cancel, repeat);
#endif
      CheckInterleaving(Pause::kRelief, cancel, repeat);
    }
  }
  std::puts("renderer memory scenarios passed");
}
