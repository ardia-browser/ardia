#pragma once

#include <cassert>
#include <cstddef>
#include <functional>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "partition_alloc/buildflags.h"

#define BUILDFLAG(flag) (flag)
#define IS_MAC 1

namespace base {
struct Location {};
using OnceClosure = std::function<void()>;
}

#define FROM_HERE base::Location{}

namespace fake {
inline const auto main_thread = std::this_thread::get_id();
inline std::vector<std::string> calls;
inline bool accept_tasks = true;
inline std::vector<base::OnceClosure> tasks;

inline void RecordMain(const char* operation) {
  assert(std::this_thread::get_id() == main_thread);
  calls.emplace_back(operation);
}

inline void RecordWorker(const char* operation) {
  assert(std::this_thread::get_id() != main_thread);
  calls.emplace_back(operation);
}
}

namespace base {
struct Process {
  enum class Priority { kBestEffort, kUserVisible, kUserBlocking };
};

enum class TaskPriority { BEST_EFFORT };
enum class TaskShutdownBehavior { SKIP_ON_SHUTDOWN };
struct TaskTraits {
  TaskPriority priority;
  TaskShutdownBehavior shutdown;
};

struct ThreadPool {
  static bool PostTask(const Location&,
                       const TaskTraits& traits,
                       OnceClosure work) {
    assert(std::this_thread::get_id() == fake::main_thread);
    assert(traits.priority == TaskPriority::BEST_EFFORT);
    assert(traits.shutdown == TaskShutdownBehavior::SKIP_ON_SHUTDOWN);
    if (!fake::accept_tasks) {
      return false;
    }
    fake::tasks.push_back(std::move(work));
    return true;
  }
};

struct DiscardableMemoryAllocator {
  static inline bool available = true;
  static bool HasInstance() { return available; }
  static DiscardableMemoryAllocator* GetInstance() {
    assert(available);
    static DiscardableMemoryAllocator instance;
    return &instance;
  }
  void ReleaseFreeMemory() { fake::RecordMain("discardable"); }
};

template <typename T>
T BindOnce(T function) {
  return function;
}
template <typename T, typename Arg>
OnceClosure BindOnce(T function, Arg arg) {
  return [function, arg]() { function(arg); };
}
template <typename T>
T* Unretained(T* value) {
  return value;
}
template <typename T, typename U>
int BindRepeating(T, U*) {
  return 0;
}
template <typename T>
struct NoDestructor {
  T value;
  template <typename... Args>
  explicit NoDestructor(Args... args) : value(args...) {}
  T& operator*() { return value; }
};
}

struct SkGraphics {
  static void PurgeResourceCache() { fake::RecordMain("skia"); }
};

#if PA_BUILDFLAG(USE_PARTITION_ALLOC)
namespace partition_alloc {
struct MemoryReclaimer {
  static MemoryReclaimer* Instance() {
    static MemoryReclaimer instance;
    return &instance;
  }
  void ReclaimAll() { fake::RecordWorker("partition_alloc"); }
};
}
#endif

struct _malloc_zone_t;
using malloc_zone_t = struct _malloc_zone_t;

inline size_t malloc_zone_pressure_relief(malloc_zone_t* zone, size_t goal) {
  assert(!zone && goal == (16u << 20));
  fake::RecordWorker("malloc");
  return 0;
}

struct GURL {
  explicit GURL(const char*) {}
};
namespace blink {
struct WebString {
  static WebString FromUtf8(const std::string&) { return {}; }
};
struct WebURL {
  explicit WebURL(GURL) {}
};
struct WebScriptSource {
  WebString code;
  WebScriptSource(WebString, WebURL) {}
};
struct AssociatedInterfaceRegistry {
  template <typename T>
  void AddInterface(int) {}
  void RemoveInterface(const char*) {}
};
}

namespace ardiacore::mojom {
struct ACRendererConfig {
  static constexpr char Name_[] = "ACRendererConfig";
  virtual void SetPageScript(const std::string&) = 0;
  virtual void ReleaseFreeDiscardableMemory() = 0;
};
}

namespace mojo {
template <typename T>
struct PendingAssociatedReceiver {};
template <typename T>
struct AssociatedReceiverSet {
  void Add(T*, PendingAssociatedReceiver<T>) {}
};
template <typename T>
struct AssociatedRemote {
  T* target = nullptr;
  T* operator->() { return target; }
};
}

namespace IPC {
struct ChannelProxy {
  ardiacore::mojom::ACRendererConfig* target;
  int requests = 0;
  void GetRemoteAssociatedInterface(
      mojo::AssociatedRemote<ardiacore::mojom::ACRendererConfig>* remote) {
    ++requests;
    remote->target = target;
  }
};
}

namespace content {
struct RenderThreadObserver {
  virtual ~RenderThreadObserver() = default;
  virtual void RegisterMojoInterfaces(blink::AssociatedInterfaceRegistry*) = 0;
  virtual void UnregisterMojoInterfaces(
      blink::AssociatedInterfaceRegistry*) = 0;
};
struct RenderProcessHost {
  bool live;
  bool ready;
  size_t visible;
  base::Process::Priority priority;
  IPC::ChannelProxy* channel;
  bool IsInitializedAndNotDead() const { return live; }
  bool IsReady() const { return ready; }
  size_t VisibleClientCount() const { return visible; }
  base::Process::Priority GetPriority() const { return priority; }
  IPC::ChannelProxy* GetChannel() { return channel; }

  static inline std::vector<RenderProcessHost*> hosts;
  struct Iterator {
    size_t index = 0;
    bool IsAtEnd() { return index == hosts.size(); }
    void Advance() { ++index; }
    RenderProcessHost* GetCurrentValue() { return hosts.at(index); }
  };
  static Iterator AllHostsIterator() { return {}; }
};
}

struct WebDatabase {
  WebDatabase* GetSQLConnection() { return this; }
  void TrimMemory() {}
};
namespace autofill {
struct AutofillWebDataBackend {
  WebDatabase* GetDatabase() { return nullptr; }
};
}
struct Profile {
  bool IsRegularProfile() { return true; }
  bool ShutdownStarted() { return false; }
};
struct ProfileManager {
  std::vector<Profile*> GetLoadedProfiles() { return {}; }
};
enum class ServiceAccessType { IMPLICIT_ACCESS };
struct WebDataServiceFactory {
  static WebDataServiceFactory* GetForProfileIfExists(Profile*,
                                                      ServiceAccessType) {
    return nullptr;
  }
  WebDataServiceFactory* GetProfileAutofillWebData() { return nullptr; }
  WebDataServiceFactory* GetAccountAutofillWebData() { return nullptr; }
  void GetAutofillBackend(void (*)(autofill::AutofillWebDataBackend*)) {}
};
struct BrowserProcess {
  bool shutting_down = false;
  bool IsShuttingDown() { return shutting_down; }
  ProfileManager* profile_manager() { return nullptr; }
};
inline BrowserProcess* g_browser_process = nullptr;
