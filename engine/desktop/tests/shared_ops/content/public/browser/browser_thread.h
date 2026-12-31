#pragma once
#include "base/task/single_thread_task_runner.h"
namespace content {
struct BrowserThreadTraits {};
inline base::SingleThreadTaskRunner* GetUIThreadTaskRunner(BrowserThreadTraits) {
  return base::SingleThreadTaskRunner::GetCurrentDefault();
}
}
