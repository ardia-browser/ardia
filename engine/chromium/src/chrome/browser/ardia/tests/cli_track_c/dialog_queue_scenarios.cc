// Copyright 2026 Ardia. Apache-2.0.

#include <cassert>
#include <cstdint>
#include <deque>
#include <iostream>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <utility>

#include "base/functional/bind.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "chrome/browser/ardia/ac_cli_tab_interceptors_policy.h"

namespace base {
std::string UTF16ToUTF8(const std::u16string& text) {
  return std::string(text.begin(), text.end());
}
std::u16string UTF8ToUTF16(const std::string& text) {
  return std::u16string(text.begin(), text.end());
}
}

namespace content {
struct WebContents {
  bool client_attached = false;
};
struct DevToolsAgentHost {
  static bool IsDebuggerAttached(WebContents* contents) {
    return contents->client_attached;
  }
};
struct JavaScriptDialogManager {
  using DialogClosedCallback =
      base::OnceCallback<void(bool, const std::u16string&)>;
  virtual ~JavaScriptDialogManager() = default;
  virtual bool HandleJavaScriptDialog(WebContents*, bool, const std::u16string*) {
    return false;
  }
};
}

namespace ardia {

class DialogHost : public content::JavaScriptDialogManager {
 public:
  DialogHost(content::WebContents* contents, TabInterceptorPolicy policy)
      : contents_(contents), policy_(std::move(policy)) {}
  content::WebContents* web_contents() { return contents_; }

#include "dialog_host_public.inc"
#include "dialog_host_private.inc"

  content::WebContents* contents_;
  TabInterceptorPolicy policy_;
  int64_t next_dialog_id_ = 1;
  std::deque<CapturedDialog> dialogs_;
  std::map<int64_t, PendingDialog> pending_;
  base::WeakPtrFactory<DialogHost> weak_factory_{this};
};

struct PageAnswer {
  bool accepted;
  std::u16string text;
};

struct OpenDialog {
  std::optional<PageAnswer> page;
  int answers = 0;

  void Answer(bool accepted, const std::u16string& text) {
    if (page) return;
    page = PageAnswer{accepted, text};
    ++answers;
  }
};

void Open(DialogHost& host, OpenDialog& dialog, const std::string& kind) {
  host.HandleDialog(kind, "Proceed?", "guest", "https://a.example/",
                    [&dialog](bool accepted, const std::u16string& text) {
                      dialog.Answer(accepted, text);
                    });
}

void AnswerThroughDevTools(DialogHost& host, OpenDialog& dialog, bool accept,
                           const std::u16string* text) {
  dialog.Answer(accept, text ? *text : std::u16string());
  assert(host.HandleJavaScriptDialog(host.web_contents(), accept, text));
}

enum class End { kDevToolsAccept, kDevToolsDismiss, kSocketAccept, kTimeout, kNavigated };

TabInterceptorPolicy Explicit(const char* mode) {
  TabInterceptorPolicy policy = OwnedTabDefaultInterceptorPolicy();
  base::DictValue patch;
  patch.Set("dialogs", base::DictValue().Set("mode", mode));
  std::string error;
  assert(ParseInterceptorPolicyPatch(patch, &policy, false, &error));
  return policy;
}

void TestEveryWayADialogEnds() {
  const std::u16string text = u"Ada";
  for (const char* rule : {"default", "queue", "auto"}) {
    for (bool attached : {false, true}) {
      for (const char* kind : {"alert", "confirm", "prompt", "beforeunload"}) {
        for (End end : {End::kDevToolsAccept, End::kDevToolsDismiss,
                        End::kSocketAccept, End::kTimeout, End::kNavigated}) {
          base::OneShotTimer::ClearAll();
          content::WebContents contents{attached};
          const bool is_default = rule == std::string("default");
          DialogHost host(&contents, is_default ? OwnedTabDefaultInterceptorPolicy()
                                                : Explicit(rule));
          OpenDialog dialog;
          Open(host, dialog, kind);
          const bool waits =
              rule == std::string("queue") || (is_default && attached);
          assert(host.pending_.size() == (waits ? 1u : 0u));
          assert(dialog.page.has_value() == !waits);
          if (!waits) {
            assert(!dialog.page->accepted);
            assert(host.dialogs_.back().resolution == "auto");
            assert(!host.HandleJavaScriptDialog(&contents, true, nullptr));
            continue;
          }
          base::OneShotTimer::AdvanceAndRun(
              base::Milliseconds(kDefaultDialogTimeoutMs - 1));
          assert(!dialog.page && !host.dialogs_.back().answered);
          bool accepted = false;
          std::u16string given;
          std::string resolution = "answered";
          switch (end) {
            case End::kDevToolsAccept:
              accepted = true;
              given = text;
              AnswerThroughDevTools(host, dialog, true, &text);
              break;
            case End::kDevToolsDismiss:
              AnswerThroughDevTools(host, dialog, false, nullptr);
              break;
            case End::kSocketAccept:
              accepted = true;
              given = text;
              assert(host.AnswerDialog(host.dialogs_.back().id, true, "Ada", nullptr));
              break;
            case End::kTimeout:
              resolution = "timeout";
              base::OneShotTimer::AdvanceAndRun(base::Milliseconds(1));
              break;
            case End::kNavigated:
              resolution = "navigated";
              host.CancelAllPendingDialogs("navigated");
              break;
          }
          assert(host.pending_.empty() && dialog.answers == 1);
          assert(dialog.page->accepted == accepted && dialog.page->text == given);
          const CapturedDialog& kept = host.dialogs_.back();
          assert(kept.kind == kind && kept.answered);
          assert(kept.accepted == accepted && kept.resolution == resolution);
          assert(kept.prompt_text == base::UTF16ToUTF8(given));
          base::OneShotTimer::AdvanceAndRun(
              base::Milliseconds(kDefaultDialogTimeoutMs));
          assert(host.dialogs_.back().resolution == resolution);
        }
      }
    }
  }
}

void TestAnAnswerEndsOnlyTheNewestDialog() {
  base::OneShotTimer::ClearAll();
  content::WebContents contents{true};
  DialogHost host(&contents, OwnedTabDefaultInterceptorPolicy());
  OpenDialog first, second;
  Open(host, first, "confirm");
  Open(host, second, "confirm");
  AnswerThroughDevTools(host, second, true, nullptr);
  assert(!first.page && host.pending_.size() == 1);
  assert(!host.dialogs_.front().answered && host.dialogs_.back().accepted);
}

}

int main() {
  ardia::TestEveryWayADialogEnds();
  ardia::TestAnAnswerEndsOnlyTheNewestDialog();
  std::cout << "track c dialog queue scenarios passed\n";
  return 0;
}
