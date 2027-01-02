#include <cassert>
#include <functional>
#include <iostream>
#include <map>
#include <memory>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

#define FROM_HERE 0

struct Extension {};
struct SkBitmap {};
struct Profile {
  Extension extension;
  bool installed = true;
  bool escalated = true;
  bool enabled = false;
};

namespace gfx {
struct NativeWindow {
  void* window = nullptr;
};
}

namespace content {
struct WebContents {
  Profile* profile;
};
}

namespace base {

std::vector<std::function<void()>> g_tasks;

void RunTasks() {
  for (auto& task : std::exchange(g_tasks, {})) {
    task();
  }
}

template <typename T>
struct WeakPtr {
  std::shared_ptr<T*> target;
};

template <typename T>
class WeakPtrFactory {
 public:
  explicit WeakPtrFactory(T* target) : target_(std::make_shared<T*>(target)) {}
  WeakPtr<T> GetWeakPtr() { return {target_}; }
  void InvalidateWeakPtrs() { *target_ = nullptr; }

 private:
  std::shared_ptr<T*> target_;
};

template <typename F, typename... Bound>
auto BindOnce(F function, Bound&&... bound) {
  auto held = std::make_shared<std::tuple<std::decay_t<Bound>...>>(std::forward<Bound>(bound)...);
  return [function, held](auto... rest) {
    std::apply(
        [&](auto&... values) {
          if constexpr (std::is_member_function_pointer_v<F>) {
            [&](auto& weak, auto&... others) {
              if (auto* target = *weak.target) {
                (target->*function)(std::move(others)..., std::move(rest)...);
              }
            }(values...);
          } else {
            function(std::move(values)..., std::move(rest)...);
          }
        },
        *held);
  };
}

struct SequencedTaskRunner {
  static SequencedTaskRunner* GetCurrentDefault() {
    static SequencedTaskRunner runner;
    return &runner;
  }
  void PostTask(int, std::function<void()> task) { g_tasks.push_back(std::move(task)); }
};

}

namespace extensions {

struct InstallPromptData {
  enum PromptType { RE_ENABLE_PROMPT };
  explicit InstallPromptData(PromptType type) : type(type) {}
  PromptType type;
};

struct ExtensionPrefs {
  Profile* profile;
  static ExtensionPrefs* Get(Profile* profile) {
    static ExtensionPrefs prefs;
    prefs.profile = profile;
    return &prefs;
  }
  bool DidExtensionEscalatePermissions(const std::string&) { return profile->escalated; }
};

}

class ExtensionInstallPrompt {
 public:
  enum class Result { ACCEPTED, USER_CANCELED, ABORTED };
  struct DoneCallbackPayload {
    const Result result;
  };
  using DoneCallback = std::function<void(DoneCallbackPayload)>;
  using ShowDialogCallback = int;

  ExtensionInstallPrompt(content::WebContents* contents, std::unique_ptr<extensions::InstallPromptData> data)
      : page(contents), profile(contents->profile), data_(std::move(data)) {
    ++alive;
  }
  ExtensionInstallPrompt(Profile* profile, gfx::NativeWindow window, std::unique_ptr<extensions::InstallPromptData> data)
      : profile(profile), data_(std::move(data)) {
    assert(!window.window);
    ++alive;
  }
  ~ExtensionInstallPrompt() { --alive; }

  static extensions::InstallPromptData::PromptType GetReEnablePromptTypeForExtension(Profile*, const Extension*) {
    return extensions::InstallPromptData::RE_ENABLE_PROMPT;
  }
  static ShowDialogCallback GetDefaultShowDialogCallback() { return 0; }

  void ShowDialog(DoneCallback done, const Extension* extension, const SkBitmap*, const ShowDialogCallback&) {
    assert(extension == &profile->extension);
    asked = this;
    answer = std::move(done);
    if (answers_at_once) {
      std::exchange(answer, nullptr)({Result::ACCEPTED});
    }
    assert(data_);
  }

  static inline ExtensionInstallPrompt* asked = nullptr;
  static inline DoneCallback answer;
  static inline bool answers_at_once = false;
  static inline int alive = 0;

  content::WebContents* page = nullptr;
  Profile* profile;

 private:
  std::unique_ptr<extensions::InstallPromptData> data_;
};

class Reply {
 public:
  explicit Reply(std::string* sent) : sent_(sent) {}
  Reply(Reply&& other) : sent_(std::exchange(other.sent_, nullptr)) {}
  ~Reply() {
    if (sent_) {
      *sent_ = "no reply";
    }
  }
  void Ok() { *std::exchange(sent_, nullptr) = "ok"; }
  void Error(std::string message) { *std::exchange(sent_, nullptr) = std::move(message); }

 private:
  std::string* sent_;
};

content::WebContents* g_page = nullptr;

content::WebContents* PromptTab(Profile*) { return g_page; }

const Extension* Find(Profile* profile, const std::string&) {
  return profile->installed ? &profile->extension : nullptr;
}

struct Delegate {
  void EnableExtension(Profile* profile, const std::string&) { profile->enabled = true; }
};

Delegate* ManagementDelegate(Profile*) {
  static Delegate delegate;
  return &delegate;
}

struct ProfileState {
  explicit ProfileState(Profile* profile) : profile_(profile) {}
  virtual ~ProfileState() = default;
  virtual void Release() = 0;
  Profile* profile() { return profile_; }
  Profile* profile_;
};

class ExtensionsState : public ProfileState {
 public:
  using ProfileState::ProfileState;
#include "prompt.inc"
  base::WeakPtrFactory<ExtensionsState> weak_factory_{this};
};

using Prompt = ExtensionInstallPrompt;

void Asks(content::WebContents* page, Prompt::Result result, bool enabled) {
  Profile profile;
  if (page) {
    page->profile = &profile;
  }
  g_page = page;
  ExtensionsState state(&profile);
  std::string sent;
  state.CheckPermissionsIncrease("reader", Reply(&sent));
  assert(sent.empty() && !profile.enabled && Prompt::alive == 1);
  assert(Prompt::asked->page == page && Prompt::asked->profile == &profile);
  std::exchange(Prompt::answer, nullptr)({result});
  assert(profile.enabled == enabled);
  assert(sent == (enabled ? "ok" : "The user didn't re-enable the extension"));
  base::RunTasks();
  assert(Prompt::alive == 0);
}

int main() {
  content::WebContents page{};
  for (content::WebContents* parent : {&page, static_cast<content::WebContents*>(nullptr)}) {
    Asks(parent, Prompt::Result::ACCEPTED, true);
    Asks(parent, Prompt::Result::USER_CANCELED, false);
    Asks(parent, Prompt::Result::ABORTED, false);
  }

  {
    Profile profile;
    ExtensionsState state(&profile);
    std::string sent;
    Prompt::answers_at_once = true;
    state.CheckPermissionsIncrease("reader", Reply(&sent));
    Prompt::answers_at_once = false;
    assert(sent == "ok" && profile.enabled && Prompt::alive == 1);
    base::RunTasks();
    assert(Prompt::alive == 0);
  }

  {
    Profile profile;
    ExtensionsState state(&profile);
    std::string sent;
    state.CheckPermissionsIncrease("reader", Reply(&sent));
    state.Release();
    assert(Prompt::alive == 0);
    std::exchange(Prompt::answer, nullptr)({Prompt::Result::ACCEPTED});
    assert(!profile.enabled && sent == "no reply");
  }

  {
    Profile profile;
    profile.escalated = false;
    ExtensionsState state(&profile);
    std::string sent;
    state.CheckPermissionsIncrease("reader", Reply(&sent));
    assert(sent == "ok" && profile.enabled && Prompt::alive == 0);
  }

  std::cout << "extension prompts passed\n";
}
