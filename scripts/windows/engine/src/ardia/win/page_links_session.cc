#include "ardia/win/page_links.h"

#include <map>
#include <string>
#include <string_view>
#include <utility>

#include "ardia/core/ac_launch_switches.h"
#include "ardia/win/main.h"
#include "ardia/win/page_links_internal.h"
#include "ardia/win/page_links_script.h"
#include "ardia/win/page_theme_script.h"
#include "ardia/win/tab_calls.h"
#include "ardia/win/tab_state.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/location.h"
#include "base/task/single_thread_task_runner.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"

namespace ardia_win {

using namespace links;

namespace {

constexpr size_t kReportsKeptForTest = 8;

}

void PageLinks::FrameCommitted(content::RenderFrameHost* frame,
                               bool restored) {
  if (frame && !frame->IsInPrimaryMainFrame()) {
    AttachFrame(frame);
  }
  if (!host_) {
    Attach();
  } else if (!script_id_ && !registering_ && !enabling_) {
    Register();
  }
  if (restored) {
    for (const auto& entry : contexts_) {
      SendConfig(entry.first.first, entry.first.second);
    }
  }
  GetWebContents().ForEachRenderFrameHost([this](content::RenderFrameHost* child) {
    if (!child->IsInPrimaryMainFrame()) {
      AttachFrame(child);
    }
  });
}

void PageLinks::RenderFrameDeleted(content::RenderFrameHost* frame) {
  if (!frame) {
    return;
  }
  auto mapping = frame_agents_.find(frame->GetGlobalId());
  if (mapping == frame_agents_.end()) {
    return;
  }
  content::DevToolsAgentHost* agent_host = mapping->second;
  frame_agents_.erase(mapping);
  for (const auto& entry : frame_agents_) {
    if (entry.second == agent_host) {
      return;
    }
  }
  auto retained = frame_hosts_.find(agent_host);
  if (retained == frame_hosts_.end()) {
    return;
  }
  retained->second->DetachClient(this);
  frame_hosts_.erase(retained);
  frame_scripts_.erase(agent_host);
  frame_registration_.erase(agent_host);
  std::erase_if(contexts_, [agent_host](const auto& entry) {
    return entry.first.first == agent_host;
  });
  CancelPendingForHost(agent_host);
}

void PageLinks::ReattachForTest() {
  if (!host_) {
    return;
  }
  scoped_refptr<content::DevToolsAgentHost> host = host_;
  host->DetachClient(this);
  AgentHostClosed(host.get());
}

void PageLinks::Note(std::string_view what, bool failed) {
  if (!ardiacore::TestInstance()) {
    return;
  }
  NoteForTest(std::string(what) + " " + Tag() + (failed ? " (error)" : ""));
}

void PageLinks::ResetSession() {
  content::DevToolsAgentHost* main_host = host_.get();
  host_ = nullptr;
  std::erase_if(contexts_, [main_host](const auto& entry) {
    return entry.first.first == main_host;
  });
  script_id_.reset();
  replacing_.reset();
  enabling_ = false;
  registering_ = false;
  std::vector<Answer> pending;
  for (auto it = pending_.begin(); it != pending_.end();) {
    if (pending_hosts_[it->first] == main_host) {
      pending_hosts_.erase(it->first);
      pending.push_back(std::move(it->second));
      it = pending_.erase(it);
    } else {
      ++it;
    }
  }
  for (auto& answer : pending) {
    std::move(answer).Run(std::nullopt);
  }
}

void PageLinks::Recover() {
  if (!host_ || recovering_) {
    return;
  }
  recovering_ = true;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&PageLinks::RecoverNow,
                                weak_factory_.GetWeakPtr(), session_));
}

void PageLinks::RecoverNow(int session) {
  recovering_ = false;
  if (session != session_ || !host_ || GetWebContents().IsBeingDestroyed()) {
    return;
  }
  Note("links registration failed, dropping the session");
  scoped_refptr<content::DevToolsAgentHost> host = host_;
  ResetSession();
  host->DetachClient(this);
  if (!reattach_spent_) {
    reattach_spent_ = true;
    Attach();
  }
}

void PageLinks::ScheduleReattach() {
  if (reattach_spent_ || GetWebContents().IsBeingDestroyed()) {
    return;
  }
  reattach_spent_ = true;
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(&PageLinks::Reattach, weak_factory_.GetWeakPtr()));
}

void PageLinks::Reattach() {
  if (!host_ && !GetWebContents().IsBeingDestroyed()) {
    Attach();
  }
}

bool PageLinks::Attach() {
  if (host_) {
    return true;
  }
  if (GetWebContents().IsBeingDestroyed()) {
    return false;
  }
  Note("links attach");
  host_ = content::DevToolsAgentHost::GetOrCreateFor(&GetWebContents());
  if (!host_ || !host_->AttachClient(this)) {
    Note("links attach refused");
    host_ = nullptr;
    return false;
  }
  ++session_;
  UnmarkEngineDevTools(&GetWebContents());
  content::DevToolsAgentHost* main_host = host_.get();
  std::erase_if(contexts_, [main_host](const auto& entry) {
    return entry.first.first == main_host;
  });
  Register();
  GetWebContents().ForEachRenderFrameHost([this](content::RenderFrameHost* frame) {
    if (!frame->IsInPrimaryMainFrame()) {
      AttachFrame(frame);
    }
  });
  Note("links attached");
  return true;
}

void PageLinks::AttachFrame(content::RenderFrameHost* frame) {
  if (!host_ || !frame || !frame->IsActive() ||
      GetWebContents().IsBeingDestroyed()) {
    return;
  }
  scoped_refptr<content::DevToolsAgentHost> host =
      content::DevToolsAgentHost::GetOrCreateFor(frame);
  if (!host || host.get() == host_.get()) {
    return;
  }
  if (frame_hosts_.contains(host.get())) {
    frame_agents_[frame->GetGlobalId()] = host.get();
    return;
  }
  if (!host->AttachClient(this)) {
    Note("links frame attach refused");
    return;
  }
  frame_hosts_.emplace(host.get(), host);
  frame_agents_[frame->GetGlobalId()] = host.get();
  Note("links frame attached");
  CallOn(host.get(), "Page.enable", base::DictValue(), base::DoNothing());
  CallOn(host.get(), "Runtime.enable", base::DictValue(),
         base::BindOnce(&PageLinks::FrameHostRuntimeEnabled,
                        weak_factory_.GetWeakPtr(), host.get()));
}

void PageLinks::FrameHostRuntimeEnabled(
    content::DevToolsAgentHost* host,
    std::optional<base::DictValue> answer) {
  if (!frame_hosts_.contains(host) || !answer) {
    return;
  }
  base::DictValue binding;
  binding.Set("name", kBinding);
  binding.Set("executionContextName", kWorld);
  CallOn(host, "Runtime.addBinding", std::move(binding),
         base::BindOnce(&PageLinks::FrameHostBindingAdded,
                        weak_factory_.GetWeakPtr(), host));
}

void PageLinks::FrameHostBindingAdded(
    content::DevToolsAgentHost* host,
    std::optional<base::DictValue> answer) {
  if (frame_hosts_.contains(host) && answer) {
    RegisterFrameHost(host);
  }
}

void PageLinks::RegisterFrameHost(content::DevToolsAgentHost* host) {
  if (!frame_hosts_.contains(host)) {
    return;
  }
  auto& registration = frame_registration_[host];
  std::optional<int> config_generation =
      registration.Begin(ConfigGeneration());
  if (!config_generation) {
    return;
  }
  base::DictValue params;
  params.Set("source", SourceForNewDocuments());
  params.Set("worldName", kWorld);
  params.Set("runImmediately", true);
  CallOn(host, "Page.addScriptToEvaluateOnNewDocument", std::move(params),
         base::BindOnce(&PageLinks::FrameHostScriptAdded,
                        weak_factory_.GetWeakPtr(), host, *config_generation));
}

void PageLinks::FrameHostScriptAdded(
    content::DevToolsAgentHost* host,
    int config_generation,
    std::optional<base::DictValue> answer) {
  if (!frame_hosts_.contains(host)) {
    return;
  }
  auto registration = frame_registration_.find(host);
  if (registration == frame_registration_.end()) {
    return;
  }
  const std::string* id = answer ? answer->FindString("identifier") : nullptr;
  const bool retry = registration->second.Complete(
      config_generation, id != nullptr, ConfigGeneration());
  if (!id) {
    Note("links frame script registration failed", true);
    if (retry) {
      RegisterFrameHost(host);
    }
    return;
  }
  auto old = frame_scripts_.find(host);
  std::optional<std::string> old_id;
  if (old != frame_scripts_.end()) {
    old_id = std::move(old->second);
  }
  frame_scripts_[host] = *id;
  if (old_id) {
    base::DictValue params;
    params.Set("identifier", *old_id);
    CallOn(host, "Page.removeScriptToEvaluateOnNewDocument",
           std::move(params), base::DoNothing());
  }
  if (retry) {
    RegisterFrameHost(host);
  }
}

void PageLinks::CancelPendingForHost(content::DevToolsAgentHost* host) {
  std::vector<Answer> pending;
  for (auto it = pending_.begin(); it != pending_.end();) {
    auto owner = pending_hosts_.find(it->first);
    if (owner != pending_hosts_.end() && owner->second == host) {
      pending_hosts_.erase(owner);
      pending.push_back(std::move(it->second));
      it = pending_.erase(it);
    } else {
      ++it;
    }
  }
  for (auto& answer : pending) {
    std::move(answer).Run(std::nullopt);
  }
}

std::string PageLinks::Tag() {
  TabState* tab = TabState::FromWebContents(&GetWebContents());
  return tab ? tab->key() : std::string("(no tab)");
}

void PageLinks::Register() {
  script_id_.reset();
  replacing_.reset();
  enabling_ = true;
  registering_ = true;
  Call("Page.enable", base::DictValue(), base::DoNothing());
  Call("Runtime.enable", base::DictValue(),
       base::BindOnce(&PageLinks::RuntimeEnabled, weak_factory_.GetWeakPtr()));
}

void PageLinks::RuntimeEnabled(std::optional<base::DictValue> answer) {
  Note("links runtime enabled", !answer);
  if (!host_) {
    return;
  }
  enabling_ = false;
  if (!answer) {
    registering_ = false;
    Recover();
    return;
  }
  base::DictValue binding;
  binding.Set("name", kBinding);
  binding.Set("executionContextName", kWorld);
  Call("Runtime.addBinding", std::move(binding), base::DoNothing());
  AddScript(true);
}

void PageLinks::AddScript(bool run_now) {
  base::DictValue params;
  params.Set("source", SourceForNewDocuments());
  params.Set("worldName", kWorld);
  params.Set("runImmediately", run_now);
  registered_config_ = ConfigGeneration();
  Call("Page.addScriptToEvaluateOnNewDocument", std::move(params),
       base::BindOnce(&PageLinks::ScriptAdded, weak_factory_.GetWeakPtr()));
}

void PageLinks::ScriptAdded(std::optional<base::DictValue> added) {
  Note("links script added", !added);
  if (!host_) {
    return;
  }
  registering_ = false;
  const std::string* id = added ? added->FindString("identifier") : nullptr;
  std::optional<std::string> replaced = std::move(replacing_);
  replacing_.reset();
  if (!id) {
    script_id_ = std::move(replaced);
    Recover();
    return;
  }
  reattach_spent_ = false;
  script_id_ = *id;
  if (replaced) {
    base::DictValue old;
    old.Set("identifier", *replaced);
    Call("Page.removeScriptToEvaluateOnNewDocument", std::move(old),
         base::DoNothing());
  }
  if (registered_config_ != ConfigGeneration()) {
    PushConfig();
  }
}

std::string PageLinks::SourceForNewDocuments() {
  return std::string(kLinkScript) + "\n" + kThemeScript +
         "\nglobalThis.ardiaPeek && globalThis.ardiaPeek.config(" +
         ConfigJson() + ");";
}

content::RenderFrameHost* PageLinks::ActiveFrameWithToken(
    const std::string& token) {
  content::RenderFrameHost* found = nullptr;
  GetWebContents().ForEachRenderFrameHost(
      [&token, &found](content::RenderFrameHost* frame) {
        if (!found && frame->IsActive() &&
            frame->GetDevToolsFrameToken().ToString() == token) {
          found = frame;
        }
      });
  return found;
}

void PageLinks::ContextCreated(content::DevToolsAgentHost* agent_host,
                               const base::DictValue& params) {
  const base::DictValue* context = params.FindDict("context");
  std::optional<int> id = context ? context->FindInt("id") : std::nullopt;
  const std::string* name = context ? context->FindString("name") : nullptr;
  if (!id || !name || *name != kWorld) {
    return;
  }
  const base::DictValue* aux = context->FindDict("auxData");
  const std::string* frame_id = aux ? aux->FindString("frameId") : nullptr;
  if (!frame_id) {
    NoteReportForTest("context", "", "no frameId");
    return;
  }
  contexts_[ContextKey{agent_host, *id}] = Context{*frame_id};
  SendConfig(agent_host, *id);
}

void PageLinks::NoteReportForTest(const std::string& kind,
                                  const std::string& url,
                                  const std::string& outcome) {
  if (!ardiacore::TestInstance()) {
    return;
  }
  base::DictValue report;
  report.Set("kind", kind);
  report.Set("url", url);
  report.Set("outcome", outcome);
  report.Set("seq", ++report_seq_);
  reports_for_test_.push_back(std::move(report));
  if (reports_for_test_.size() > kReportsKeptForTest) {
    reports_for_test_.erase(reports_for_test_.begin());
  }
}

base::ListValue PageLinks::ReportsForTest() const {
  base::ListValue reports;
  for (const base::DictValue& report : reports_for_test_) {
    reports.Append(report.Clone());
  }
  return reports;
}

void PageLinks::Call(const std::string& method,
                     base::DictValue params,
                     Answer answer) {
  if (!Attach()) {
    std::move(answer).Run(std::nullopt);
    return;
  }
  CallOn(host_.get(), method, std::move(params), std::move(answer));
}

void PageLinks::CallOn(content::DevToolsAgentHost* agent_host,
                       const std::string& method,
                       base::DictValue params,
                       Answer answer) {
  if (!agent_host) {
    std::move(answer).Run(std::nullopt);
    return;
  }
  const int id = next_id_++;
  base::DictValue message;
  message.Set("id", id);
  message.Set("method", method);
  message.Set("params", std::move(params));
  std::optional<std::string> json = base::WriteJson(message);
  if (!json) {
    std::move(answer).Run(std::nullopt);
    return;
  }
  pending_[id] = std::move(answer);
  pending_hosts_[id] = agent_host;
  agent_host->DispatchProtocolMessage(this, base::as_byte_span(*json));
}

void PageLinks::Evaluate(int context, const std::string& expression) {
  Evaluate(host_.get(), context, expression);
}

void PageLinks::Evaluate(content::DevToolsAgentHost* agent_host,
                         int context,
                         const std::string& expression) {
  base::DictValue params;
  params.Set("expression", expression);
  params.Set("contextId", context);
  params.Set("silent", true);
  CallOn(agent_host, "Runtime.evaluate", std::move(params),
         base::DoNothing());
}

void PageLinks::DispatchProtocolMessage(content::DevToolsAgentHost* agent_host,
                                        base::span<const uint8_t> message) {
  const std::string_view text = base::as_string_view(message);
  if (text.starts_with("{\"method\":\"Runtime.console") ||
      text.starts_with("{\"method\":\"Runtime.exception") ||
      text.starts_with("{\"method\":\"Page.")) {
    return;
  }
  std::optional<base::DictValue> parsed = base::JSONReader::ReadDict(
      base::as_string_view(message), base::JSON_PARSE_CHROMIUM_EXTENSIONS);
  if (!parsed) {
    return;
  }
  if (std::optional<int> id = parsed->FindInt("id")) {
    auto it = pending_.find(*id);
    if (it == pending_.end() || pending_hosts_[*id] != agent_host) {
      return;
    }
    Answer answer = std::move(it->second);
    pending_.erase(it);
    pending_hosts_.erase(*id);
    if (parsed->FindDict("error")) {
      std::move(answer).Run(std::nullopt);
      return;
    }
    base::DictValue* result = parsed->FindDict("result");
    std::move(answer).Run(result ? std::move(*result) : base::DictValue());
    return;
  }
  const std::string* method = parsed->FindString("method");
  const base::DictValue* params = parsed->FindDict("params");
  if (!method || !params) {
    return;
  }
  if (*method == "Runtime.executionContextCreated") {
    ContextCreated(agent_host, *params);
    return;
  }
  if (*method == "Runtime.executionContextDestroyed") {
    if (std::optional<int> id = params->FindInt("executionContextId")) {
      contexts_.erase(ContextKey{agent_host, *id});
    }
    return;
  }
  if (*method == "Runtime.executionContextsCleared") {
    std::erase_if(contexts_, [agent_host](const auto& entry) {
      return entry.first.first == agent_host;
    });
    return;
  }
  if (*method != "Runtime.bindingCalled") {
    return;
  }
  const std::string* name = params->FindString("name");
  const std::string* payload = params->FindString("payload");
  std::optional<int> context = params->FindInt("executionContextId");
  if (!name || *name != kBinding || !payload || !context) {
    return;
  }
  Heard(agent_host, *context, *payload);
}

void PageLinks::AgentHostClosed(content::DevToolsAgentHost* agent_host) {
  if (frame_hosts_.erase(agent_host)) {
    std::erase_if(frame_agents_, [agent_host](const auto& entry) {
      return entry.second == agent_host;
    });
    frame_scripts_.erase(agent_host);
    frame_registration_.erase(agent_host);
    std::erase_if(contexts_, [agent_host](const auto& entry) {
      return entry.first.first == agent_host;
    });
    CancelPendingForHost(agent_host);
    return;
  }
  Note("links session closed");
  ResetSession();
  ScheduleReattach();
}

bool PageLinks::MayAttachToURL(const GURL& url, bool is_webui) {
  return true;
}

bool PageLinks::IsTrusted() {
  return true;
}

bool PageLinks::MayReadLocalFiles() {
  return false;
}

void PageLinks::SendConfig(content::DevToolsAgentHost* agent_host,
                           int context) {
  Evaluate(agent_host, context,
           "globalThis.ardiaPeek && globalThis.ardiaPeek.config(" +
               ConfigJson() + ");");
}

void PageLinks::PushConfig() {
  for (const auto& entry : contexts_) {
    SendConfig(entry.first.first, entry.first.second);
  }
  if (script_id_ && !registering_ &&
      registered_config_ != ConfigGeneration()) {
    replacing_ = std::move(script_id_);
    script_id_.reset();
    registering_ = true;
    AddScript(false);
  }
  for (const auto& [agent_host, retained] : frame_hosts_) {
    if (frame_registration_[agent_host].NeedsRegistration(
            ConfigGeneration())) {
      RegisterFrameHost(agent_host);
    }
  }
}

}
