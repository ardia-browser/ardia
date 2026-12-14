#include "ardia/win/api.h"

#include <windows.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <limits>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <thread>
#include <unordered_map>
#include <utility>

#include "ardia/desktop/ac_desktop_engine_api.h"
#include "ardia/win/ac_calls.h"
#include "ardia/win/host.h"
#include "ardia/win/main.h"
#include "ardia/win/profiles.h"
#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/location.h"
#include "base/memory/scoped_refptr.h"
#include "base/no_destructor.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "chrome/browser/ardia/ac_sensitive_args.h"
#include "chrome/browser/profiles/profile.h"

extern "C" void ac_engine_set_event_sink(ac_engine_event_t sink, void* context);

namespace ardia_win {

namespace {

enum class ApiPhase {
  kIdle,
  kStarting,
  kRunning,
  kStopping,
  kStopped,
};

struct ApiState {
  std::mutex mutex;
  ApiPhase phase = ApiPhase::kIdle;
  std::thread::id ui_thread;
  scoped_refptr<base::SingleThreadTaskRunner> ui_runner;
};

ApiState& State() {
  static base::NoDestructor<ApiState> state;
  return *state;
}

bool OnUiThread() {
  ApiState& state = State();
  std::lock_guard<std::mutex> lock(state.mutex);
  return state.ui_thread != std::thread::id() &&
         std::this_thread::get_id() == state.ui_thread;
}

bool CanDeliverCallback() {
  ApiState& state = State();
  std::lock_guard<std::mutex> lock(state.mutex);
  return state.phase == ApiPhase::kStarting ||
         state.phase == ApiPhase::kRunning;
}

ArdiaEngineEventSink g_sink = nullptr;
void* g_sink_context = nullptr;
ArdiaEngineAsk g_question_handler = nullptr;
void* g_question_handler_context = nullptr;

struct AnswerSlot {
  bool answered = false;
  std::string json;
};

struct QuestionRegistry {
  std::mutex mutex;
  uintptr_t next_token = 1;
  std::unordered_map<uintptr_t, AnswerSlot*> open;
};

QuestionRegistry& Questions() {
  static base::NoDestructor<QuestionRegistry> registry;
  return *registry;
}

void ARDIA_CALL OnQuestionAnswer(void* context, const char* json) {
  const uintptr_t token = reinterpret_cast<uintptr_t>(context);
  if (token == 0 || !json) {
    return;
  }
  QuestionRegistry& registry = Questions();
  std::lock_guard<std::mutex> lock(registry.mutex);
  auto found = registry.open.find(token);
  if (found == registry.open.end() || !found->second ||
      found->second->answered) {
    return;
  }
  found->second->answered = true;
  found->second->json = json;
}

void DeliverValue(ArdiaEngineReply reply,
                  uintptr_t context,
                  base::Value result) {
  if (reply) {
    reply(reinterpret_cast<void*>(context),
          ardia::desktop::SerializeJson(result).c_str());
  }
}

void Deliver(ArdiaEngineReply reply, uintptr_t context, base::DictValue result) {
  DeliverValue(reply, context, base::Value(std::move(result)));
}

void ARDIA_CALL SetEventSink(ArdiaEngineEventSink sink, void* context) {
  if (!OnUiThread()) {
    return;
  }
  g_sink = sink;
  g_sink_context = context;
}

void ARDIA_CALL HostCall(const char* verb,
                         const char* args_json,
                         uint64_t window_handle,
                         ArdiaEngineReply reply,
                         void* context) {
  ValueReply done = base::BindOnce(&DeliverValue, reply,
                                   reinterpret_cast<uintptr_t>(context));
  std::optional<base::DictValue> args = base::JSONReader::ReadDict(
      args_json && *args_json ? args_json : "{}", base::JSON_PARSE_RFC);
  if (!args) {
    std::move(done).Run(base::Value(Error("bad arguments")));
    return;
  }
  Host::Get()->Call(verb ? verb : "", std::move(*args),
                    reinterpret_cast<HWND>(static_cast<uintptr_t>(window_handle)),
                    std::move(done));
}

std::optional<std::string> CanonicalProfileNameFromPath(
    const base::FilePath& as_path) {
  if (!as_path.IsAbsolute()) {
    return std::nullopt;
  }
  const std::string base_name = as_path.BaseName().AsUTF8Unsafe();
  if (base_name == "Default") {
    return NameOfProfilePath(as_path);
  }
  if (!base_name.starts_with("Ardia ")) {
    return std::nullopt;
  }
  const std::string decoded = NameOfProfilePath(as_path);
  if (decoded.empty()) {
    return std::nullopt;
  }
  const ProfileName canonical = ParseProfileName(decoded);
  if (canonical.off_the_record || canonical.directory != base_name) {
    return std::nullopt;
  }
  return decoded;
}

std::optional<std::string> ResolveEngineCallProfile(
    std::string_view profile_name) {
  if (profile_name.find('\\') == std::string_view::npos &&
      profile_name.find('/') == std::string_view::npos) {
    return std::string(profile_name);
  }
  const base::FilePath as_path = base::FilePath::FromUTF8Unsafe(profile_name);
  if (!as_path.IsAbsolute()) {
    return std::string(profile_name);
  }
  return CanonicalProfileNameFromPath(as_path);
}

void ARDIA_CALL EngineCall(const char* name,
                           const char* profile_name,
                           const char* args_json,
                           ArdiaEngineReply reply,
                           void* context) {
  const std::string service = name ? name : "";
  ac_engine_call_t call = FindEngineCall(service);
  const uintptr_t reply_context = reinterpret_cast<uintptr_t>(context);
  if (!call) {
    Deliver(reply, reply_context, Error("unknown call"));
    return;
  }
  std::optional<std::string> resolved =
      ResolveEngineCallProfile(profile_name ? profile_name : "");
  if (!resolved) {
    Deliver(reply, reply_context, Error("unknown profile"));
    return;
  }
  std::string profile = std::move(*resolved);
  WithProfile(
      profile,
      base::BindOnce(
          [](ac_engine_call_t call, std::string service,
             bool off_the_record, ardia::Secret args, ArdiaEngineReply reply,
             uintptr_t context, Profile* profile) {
            ardia::desktop::RunEngineServiceCall(
                service, off_the_record, std::move(args), profile,
                base::BindOnce(
                    [](ac_engine_call_t call, ArdiaEngineReply reply,
                       uintptr_t context, std::string_view,
                       const std::string& directory,
                       const std::string& arguments) {
                      call(directory.c_str(), arguments.c_str(), reply,
                           reinterpret_cast<void*>(context));
                    },
                    call, reply, context),
                base::BindOnce(
                    [](ArdiaEngineReply reply, uintptr_t context,
                       std::string_view message) {
                      Deliver(reply, context, Error(message));
                    },
                    reply, context));
          },
          call, service, ParseProfileName(profile).off_the_record,
          ardia::Secret(std::string(args_json && *args_json ? args_json : "{}")),
          reply, reply_context));
}

const char* ARDIA_CALL ApiTestGateRefusal() {
  return TestGateDecision();
}

int32_t ARDIA_CALL PostTask(uint64_t delay_microseconds,
                            ArdiaEngineTask task,
                            void* context) {
  if (!task) {
    return ARDIA_ENGINE_ERROR_BAD_ARGUMENT;
  }
  constexpr uint64_t kMaxDelayMicros =
      static_cast<uint64_t>(std::numeric_limits<int64_t>::max() / 2);
  const base::TimeDelta delay = base::Microseconds(
      static_cast<int64_t>(std::min(delay_microseconds, kMaxDelayMicros)));
  const uintptr_t raw_ctx = reinterpret_cast<uintptr_t>(context);
  scoped_refptr<base::SingleThreadTaskRunner> runner;
  {
    ApiState& state = State();
    std::lock_guard<std::mutex> lock(state.mutex);
    if (state.phase != ApiPhase::kStarting &&
        state.phase != ApiPhase::kRunning) {
      return ARDIA_ENGINE_ERROR_STOPPING;
    }
    runner = state.ui_runner;
  }
  if (!runner) {
    return ARDIA_ENGINE_ERROR_STOPPING;
  }
  base::OnceClosure closure = base::BindOnce(
      [](ArdiaEngineTask fn, uintptr_t ctx) {
        if (CanDeliverCallback()) {
          fn(reinterpret_cast<void*>(ctx));
        }
      },
      task, raw_ctx);
  const bool posted =
      delay.is_zero()
          ? runner->PostTask(FROM_HERE, std::move(closure))
          : runner->PostDelayedTask(FROM_HERE, std::move(closure), delay);
  return posted ? ARDIA_ENGINE_OK : ARDIA_ENGINE_ERROR_STOPPING;
}

uint64_t ARDIA_CALL WatchFd(int32_t, uint32_t, ArdiaEngineFdReady, void*) {
  return 0;
}

void ARDIA_CALL UnwatchFd(uint64_t) {}

const ArdiaEngineDisplay* ARDIA_CALL Display() {
  if (!OnUiThread()) {
    return nullptr;
  }
  static constexpr ArdiaEngineDisplay kDisplay = {
      static_cast<uint32_t>(sizeof(ArdiaEngineDisplay)),
      ARDIA_ENGINE_SURFACE_WIN32,
      "win32",
      nullptr,
  };
  return &kDisplay;
}

int32_t ARDIA_CALL AttachWindow(const ArdiaEngineWindowSurface* surface) {
  if (!OnUiThread()) {
    return ARDIA_ENGINE_ERROR_WRONG_THREAD;
  }
  if (!CanDeliverCallback()) {
    return ARDIA_ENGINE_ERROR_STOPPING;
  }
  constexpr uint32_t kMinSurfaceSize =
      static_cast<uint32_t>(offsetof(ArdiaEngineWindowSurface, nativeDisplay));
  if (!surface || surface->size < kMinSurfaceSize ||
      surface->windowHandle == 0 ||
      surface->kind == ARDIA_ENGINE_SURFACE_NONE) {
    return ARDIA_ENGINE_ERROR_BAD_ARGUMENT;
  }
  if (surface->kind != ARDIA_ENGINE_SURFACE_WIN32) {
    return ARDIA_ENGINE_ERROR_UNSUPPORTED;
  }
  HWND hwnd =
      reinterpret_cast<HWND>(static_cast<uintptr_t>(surface->windowHandle));
  if (!hwnd || !::IsWindow(hwnd)) {
    return ARDIA_ENGINE_ERROR_BAD_ARGUMENT;
  }
  Host::Get()->AttachWindow(hwnd);
  return ARDIA_ENGINE_OK;
}

void ARDIA_CALL DetachWindow(uint64_t window_handle) {
  if (!OnUiThread() || window_handle == 0) {
    return;
  }
  Host::Get()->DetachWindow(
      reinterpret_cast<HWND>(static_cast<uintptr_t>(window_handle)));
}

void ARDIA_CALL SetQuestionHandler(ArdiaEngineAsk ask, void* context) {
  if (!OnUiThread()) {
    return;
  }
  g_question_handler = ask;
  g_question_handler_context = context;
}

void ARDIA_CALL SetDisplayDispatch(ArdiaEngineTask, void*) {}

void OnEngineEvent(void* context, const char* topic, const char* json) {
  std::optional<base::DictValue> payload =
      base::JSONReader::ReadDict(json ? json : "{}", base::JSON_PARSE_RFC);
  if (!payload) {
    return;
  }
  if (const std::string* directory = payload->FindString("profile")) {
    payload->Set("profile", NameOfProfilePath(
                                base::FilePath::FromUTF8Unsafe(*directory)));
  }
  base::DictValue event;
  event.Set("topic", topic ? topic : "");
  event.Set("payload", std::move(*payload));
  Emit("engine", std::move(event));
}

const ArdiaEngineApi kApiV1 = {
    1u,
    ARDIA_ENGINE_API_V1_SIZE,
    &SetEventSink,
    &HostCall,
    &EngineCall,
    &ApiTestGateRefusal,
    nullptr,
    nullptr,
    nullptr,
    nullptr,
    nullptr,
    nullptr,
    nullptr,
    nullptr,
};

const ArdiaEngineApi kApiV2 = {
    ARDIA_ENGINE_API_VERSION,
    static_cast<uint32_t>(sizeof(ArdiaEngineApi)),
    &SetEventSink,
    &HostCall,
    &EngineCall,
    &ApiTestGateRefusal,
    &PostTask,
    &WatchFd,
    &UnwatchFd,
    &Display,
    &AttachWindow,
    &DetachWindow,
    &SetQuestionHandler,
    &SetDisplayDispatch,
};

}

const ArdiaEngineApi* EngineApi() {
  return &kApiV2;
}

const ArdiaEngineApi* EngineApiV1() {
  return &kApiV1;
}

void BeginApiStart() {
  ApiState& state = State();
  std::lock_guard<std::mutex> lock(state.mutex);
  state.ui_thread = std::this_thread::get_id();
  state.ui_runner = base::SingleThreadTaskRunner::GetCurrentDefault();
  state.phase = ApiPhase::kStarting;
}

void FinishApiStart(bool started) {
  ApiState& state = State();
  std::lock_guard<std::mutex> lock(state.mutex);
  if (state.phase == ApiPhase::kStarting) {
    state.phase = started ? ApiPhase::kRunning : ApiPhase::kStopped;
  }
  if (!started) {
    g_sink = nullptr;
    g_sink_context = nullptr;
    g_question_handler = nullptr;
    g_question_handler_context = nullptr;
  }
}

void BeginApiStop() {
  ApiState& state = State();
  std::lock_guard<std::mutex> lock(state.mutex);
  if (state.phase == ApiPhase::kStarting || state.phase == ApiPhase::kRunning) {
    state.phase = ApiPhase::kStopping;
  } else {
    state.phase = ApiPhase::kStopped;
  }
}

void FinishApiStop() {
  {
    ApiState& state = State();
    std::lock_guard<std::mutex> lock(state.mutex);
    state.phase = ApiPhase::kStopped;
    state.ui_runner.reset();
  }
  g_sink = nullptr;
  g_sink_context = nullptr;
  g_question_handler = nullptr;
  g_question_handler_context = nullptr;
}

void WatchEngineEvents() {
  ac_engine_set_event_sink(&OnEngineEvent, nullptr);
}

void Emit(std::string_view topic, base::DictValue payload) {
  if (!g_sink || !CanDeliverCallback()) {
    return;
  }
  std::string name(topic);
  g_sink(g_sink_context, name.c_str(),
         ardia::desktop::SerializeJson(payload).c_str());
}

std::optional<std::string> AskQuestion(const base::DictValue& question) {
  if (!OnUiThread() || !CanDeliverCallback() || !g_question_handler) {
    return std::nullopt;
  }
  std::string payload = ardia::desktop::SerializeJson(question);
  AnswerSlot slot;
  QuestionRegistry& registry = Questions();
  uintptr_t token = 0;
  {
    std::lock_guard<std::mutex> lock(registry.mutex);
    do {
      token = registry.next_token++;
      if (token == 0) {
        token = registry.next_token++;
      }
    } while (registry.open.contains(token));
    registry.open.emplace(token, &slot);
  }
  struct ScopedClose {
    QuestionRegistry* registry;
    uintptr_t token;
    ~ScopedClose() {
      std::lock_guard<std::mutex> lock(registry->mutex);
      registry->open.erase(token);
    }
  } close_guard{&registry, token};
  g_question_handler(g_question_handler_context, payload.c_str(),
                     &OnQuestionAnswer, reinterpret_cast<void*>(token));
  if (!slot.answered) {
    return std::nullopt;
  }
  return std::move(slot.json);
}

base::DictValue Error(std::string_view message) {
  return ardia::desktop::ErrorDict(message);
}

}
