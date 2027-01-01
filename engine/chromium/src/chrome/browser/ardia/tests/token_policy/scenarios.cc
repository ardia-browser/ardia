#include <array>
#include <cstdio>
#include <cstdlib>
#include <map>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "base/functional/callback.h"
#include "base/values.h"
#include "chrome/browser/ardia/ac_cli_lean_mode.h"
#include "chrome/browser/ardia/ac_cli_owned_tabs.h"
#include "chrome/browser/ardia/ac_cli_page_signals.h"
#include "chrome/browser/ardia/ac_cli_token_policy_internal.h"
#include "chrome/browser/profiles/profile.h"
#include "content/public/browser/web_contents.h"

#define CHECK(cond)                                                          \
  do {                                                                       \
    if (!(cond)) {                                                           \
      std::fprintf(stderr, "CHECK failed at %s:%d: %s\n", __FILE__, __LINE__, \
                   #cond);                                                   \
      std::abort();                                                          \
    }                                                                        \
  } while (0)

namespace {

std::map<std::string, content::DevToolsAgentHost*>& Hosts() {
  static std::map<std::string, content::DevToolsAgentHost*> hosts;
  return hosts;
}

int g_signals_cancelled = 0;
int g_dispatched = 0;
bool g_explicit = false;
int g_leases_released = 0;

}

namespace content {
void DevToolsAgentHost::DispatchProtocolMessage(DevToolsAgentHostClient*,
                                               base::span<const uint8_t>) {
  CHECK(ardia::IsCliActivation(Hosts().at("page")->contents) == g_explicit);
  CHECK(!ardia::IsCliActivation(Hosts().at("hidden")->contents));
  ++g_dispatched;
}

DevToolsAgentHost* ArdiaDevToolsAgentHostForId(const std::string& id) {
  auto found = Hosts().find(id);
  return found == Hosts().end() ? nullptr : found->second;
}
}

namespace ardia {

LeanModeOutcome::LeanModeOutcome() = default;
LeanModeOutcome::LeanModeOutcome(bool enabled, base::ScopedClosureRunner lease)
    : enabled(enabled), lease(std::move(lease)) {}
LeanModeOutcome::LeanModeOutcome(LeanModeOutcome&&) = default;
LeanModeOutcome& LeanModeOutcome::operator=(LeanModeOutcome&&) = default;
LeanModeOutcome::~LeanModeOutcome() = default;

bool IsLeanModeEnabled(content::WebContents*) { return true; }

base::expected<LeanModeOutcome, std::string> RunSetLeanMode(
    const base::DictValue&,
    content::WebContents*) {
  return LeanModeOutcome(true, base::ScopedClosureRunner(base::OnceClosure(
                                   [] { ++g_leases_released; })));
}

void NoteCliOwnedTarget(const std::string&) {}
void ForgetCliOwnedTarget(const std::string&) {}

bool IsPageSignalMethod(std::string_view method) {
  return method.starts_with("Ardia.");
}

base::ScopedClosureRunner RunPageSignal(std::string_view,
                                        const base::DictValue&,
                                        content::WebContents*,
                                        PageSignalReply,
                                        bool) {
  return base::ScopedClosureRunner(
      base::OnceClosure([] { ++g_signals_cancelled; }));
}

}

namespace {

class Client : public content::DevToolsAgentHostClient {
 public:
  void DispatchProtocolMessage(content::DevToolsAgentHost*,
                               base::span<const uint8_t>) override {}
};

class Connection {
 public:
  explicit Connection(bool direct = false) {
    page_.context = &profile_;
    page_.url = GURL("https://example.com/");
    hidden_.context = &profile_;
    hidden_.url = GURL("chrome://settings/");
    browser_target_.type = content::DevToolsAgentHost::kTypeBrowser;
    page_target_.contents = &page_;
    hidden_target_.contents = &hidden_;
    Hosts() = {{"page", &page_target_}, {"hidden", &hidden_target_}};
    policy_ = std::make_unique<ardia::cli_token_policy_internal::TokenClient>(
        &client_, direct ? &page_target_ : &browser_target_, "grant",
        base::RepeatingCallback<bool()>([] { return true; }),
        base::RepeatingClosure([] {}));
  }

  bool Send(int id,
            const std::string& session,
            const std::string& method = "Runtime.enable",
            const std::string& params = "{}") {
    std::string message = "{\"id\":" + std::to_string(id) + ",\"method\":\"" +
                          method + "\",\"params\":" + params;
    if (!session.empty()) message += ",\"sessionId\":\"" + session + "\"";
    message += "}";
    refusal_.clear();
    return policy_->DispatchCommand(message, &refusal_);
  }

  bool Event(const std::string& method,
             const std::string& params,
             const std::string& session = "") {
    std::string message =
        "{\"method\":\"" + method + "\",\"params\":" + params;
    if (!session.empty()) message += ",\"sessionId\":\"" + session + "\"";
    message += "}";
    return policy_->FilterEvent(message);
  }

  void Attach(const std::string& session, const std::string& parent) {
    CHECK(Event("Target.attachedToTarget",
                "{\"sessionId\":\"" + session +
                    "\",\"targetInfo\":{\"targetId\":\"page\"}}",
                parent));
  }

  void Detach(const std::string& session, const std::string& parent = "") {
    CHECK(Event("Target.detachedFromTarget",
                "{\"sessionId\":\"" + session + "\"}", parent));
  }

  bool Unknown() const {
    return refusal_.find("no attached session has that sessionId") !=
           std::string::npos;
  }

  ardia::cli_token_policy_internal::TokenClient& policy() { return *policy_; }

 private:
  Profile profile_;
  content::WebContents page_;
  content::WebContents hidden_;
  content::DevToolsAgentHost browser_target_;
  content::DevToolsAgentHost page_target_;
  content::DevToolsAgentHost hidden_target_;
  Client client_;
  std::unique_ptr<ardia::cli_token_policy_internal::TokenClient> policy_;
  std::string refusal_;
};

constexpr size_t kSessions = 4;
using Parents = std::array<size_t, kSessions>;

std::string Name(size_t session) {
  return session == 0 ? std::string() : "s" + std::to_string(session);
}

bool Under(const Parents& parents, size_t session, size_t ancestor) {
  while (session != 0) {
    if (session == ancestor) return true;
    session = parents[session - 1];
  }
  return false;
}

void CheckDetachInTree(const Parents& parents) {
  for (size_t gone = 1; gone <= kSessions; ++gone) {
    Connection connection;
    for (size_t session = 1; session <= kSessions; ++session) {
      connection.Attach(Name(session), Name(parents[session - 1]));
      CHECK(connection.Send(1, Name(session)));
    }
    connection.Detach(Name(gone), Name(parents[gone - 1]));
    for (size_t session = 1; session <= kSessions; ++session) {
      const bool ended = Under(parents, session, gone);
      CHECK(connection.Send(2, Name(session)) == !ended);
      CHECK(connection.Unknown() == ended);
      if (ended) {
        connection.Attach(Name(session), Name(parents[session - 1]));
        CHECK(connection.Send(1, Name(session)));
      } else {
        CHECK(!connection.Send(1, Name(session)));
        CHECK(!connection.Unknown());
      }
    }
    CHECK(connection.Send(3, ""));
  }
}

void TestDetachEndsExactlyTheSessionAndEverySessionUnderIt() {
  int trees = 0;
  Parents parents = {};
  for (parents[1] = 0; parents[1] <= 1; ++parents[1]) {
    for (parents[2] = 0; parents[2] <= 2; ++parents[2]) {
      for (parents[3] = 0; parents[3] <= 3; ++parents[3]) {
        CheckDetachInTree(parents);
        ++trees;
      }
    }
  }
  CHECK(trees == 24);
}

void TestInspectorDetachedKeepsLiveSessions() {
  Connection connection;
  connection.Attach("s1", "");
  connection.Attach("s2", "s1");
  CHECK(connection.Event("Inspector.detached",
                         R"({"reason":"Render process gone."})", "s1"));
  CHECK(connection.Send(1, "s1"));
  CHECK(connection.Send(1, "s2"));
}

void TestDetachStopsWhatTheSessionsWereRunning() {
  Connection connection;
  connection.Attach("s1", "");
  connection.Attach("s2", "s1");
  connection.Attach("other", "");
  g_signals_cancelled = 0;
  g_leases_released = 0;
  for (const char* session : {"s1", "s2", "other"}) {
    CHECK(!connection.Send(1, session, "Ardia.waitForSettled"));
    CHECK(!connection.Send(2, session, "Ardia.setLeanMode"));
  }
  CHECK(connection.Send(3, "s2", "Tracing.start"));
  CHECK(connection.policy().tracing_active());
  CHECK(g_signals_cancelled == 0 && g_leases_released == 0);
  connection.Detach("s1");
  CHECK(g_signals_cancelled == 2);
  CHECK(g_leases_released == 2);
  CHECK(!connection.policy().tracing_active());
}

void TestDetachForgetsTheTargetsItWithheld() {
  Connection connection;
  connection.Attach("s1", "");
  connection.Attach("s2", "s1");
  const std::string created = R"({"targetInfo":{"targetId":"hidden"}})";
  const std::string destroyed = R"({"targetId":"hidden"})";
  CHECK(!connection.Event("Target.targetCreated", created, "s2"));
  CHECK(!connection.Event("Target.targetCrashed", destroyed, "s2"));
  connection.Detach("s1");
  connection.Attach("s2", "");
  CHECK(connection.Event("Target.targetDestroyed", destroyed, "s2"));
}

void TestDirectPageActivation() {
  Connection connection(true);
  g_explicit = true;
  CHECK(connection.Send(1, "", "Page.bringToFront"));
  g_explicit = false;
  CHECK(!ardia::IsCliActivation(Hosts().at("page")->contents));
  CHECK(connection.Send(2, "", "Input.dispatchMouseEvent"));
}

void TestExplicitActivationOnlyDuringDispatch() {
  Connection connection;
  connection.Attach("s1", "");
  const int before = g_dispatched;
  g_explicit = true;
  CHECK(connection.Send(1, "", "Target.activateTarget", R"({"targetId":"page"})"));
  CHECK(!ardia::IsCliActivation(Hosts().at("page")->contents));
  CHECK(connection.Send(2, "s1", "Page.bringToFront"));
  CHECK(!ardia::IsCliActivation(Hosts().at("page")->contents));
  g_explicit = false;
  CHECK(connection.Send(3, "s1", "Input.dispatchMouseEvent"));
  CHECK(connection.Send(4, "s1", "Runtime.evaluate", R"js({"expression":"window.focus()"})js"));
  CHECK(!connection.Send(5, "invalid", "Page.bringToFront"));
  CHECK(g_dispatched == before + 4);
}

void TestDetachEndsWhenASessionNamesItselfAsItsParent() {
  Connection connection;
  connection.Attach("s1", "s1");
  connection.Detach("s1");
  CHECK(!connection.Send(1, "s1"));
  CHECK(connection.Unknown());
}

}

int main() {
  TestDirectPageActivation();
  TestExplicitActivationOnlyDuringDispatch();
  TestDetachEndsExactlyTheSessionAndEverySessionUnderIt();
  TestInspectorDetachedKeepsLiveSessions();
  TestDetachStopsWhatTheSessionsWereRunning();
  TestDetachForgetsTheTargetsItWithheld();
  TestDetachEndsWhenASessionNamesItselfAsItsParent();
  std::puts("token policy scenarios passed");
}
