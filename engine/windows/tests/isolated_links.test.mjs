import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const read = name => readFileSync(new URL(`../src/ardia/win/${name}.cc`, import.meta.url), "utf8");
const links = read("page_links");
const session = read("page_links_session");
const agent = read("renderer/win_page_agent");

function method(source, signature, indent = "") {
  const start = source.indexOf(signature);
  assert.notEqual(start, -1);
  const end = source.indexOf(`\n${indent}}`, start);
  assert.notEqual(end, -1);
  return source.slice(start, end + indent.length + 2);
}

test("isolated siblings get settings at commit and must have their own activation to report links", () => {
  const code = `
#include <cassert>
#include <optional>
#include <set>
#include <string>
#include <utility>
struct GURL {
  int scheme;
  bool SchemeIsHTTPOrHTTPS() const { return scheme == 1; }
  bool SchemeIsFile() const { return scheme == 2; }
};
struct Origin {
  int site;
  bool opaque() const { return !site; }
};
namespace net {
struct SchemefulSite {
  explicit SchemefulSite(Origin o) : site(o.site) {}
  int site;
  bool operator==(const SchemefulSite&) const = default;
};
}
namespace content {
struct RenderFrameHost {
  RenderFrameHost* main;
  int process;
  GURL url;
  Origin origin;
  bool active, live, error, fenced;
  bool activated = false;
  bool HasTransientUserActivation() const { return activated; }
  bool IsInPrimaryMainFrame() const { return this == main; }
  int GetGlobalFrameToken() const { return GetGlobalId(); }
  int GetWeakDocumentPtr() const { return GetGlobalId(); }
  bool IsActive() const { return active; }
  bool IsRenderFrameLive() const { return live; }
  bool IsErrorDocument() const { return error; }
  bool IsNestedWithinFencedFrame() const { return fenced; }
  int GetProcess() const { return process; }
  int GetGlobalId() const { return IsInPrimaryMainFrame() ? 2 : 1; }
  RenderFrameHost* GetMainFrame() const { return main; }
  const GURL& GetLastCommittedURL() const { return url; }
  const Origin& GetLastCommittedOrigin() const { return origin; }
};
struct WebContents {
  RenderFrameHost* main;
  RenderFrameHost* GetPrimaryMainFrame() { return main; }
  static WebContents* FromRenderFrameHost(RenderFrameHost*);
} tab;
WebContents* WebContents::FromRenderFrameHost(RenderFrameHost*) { return &tab; }
}
${method(links, "bool ScriptableDocument(")}
constexpr int kLongestMessage = 1024, kLongestUrl = 512;
namespace base {
constexpr int JSON_PARSE_RFC = 0;
struct Value { bool is_none() const { return false; } };
struct DictValue {
  std::string kind;
  const std::string* FindString(const std::string& key) const { return key == "kind" ? &kind : &url; }
  const DictValue* FindDict(const std::string& key) const { return key == "data" ? this : nullptr; }
  const Value* Find(const char*) const { return nullptr; }
  DictValue& Set(const char*, const std::string&) { return *this; }
  static inline const std::string url = "https://example.com/";
};
struct JSONReader {
  static inline int reads = 0;
  static DictValue ReadDict(const std::string& kind, int) { ++reads; return {kind}; }
};
}
std::string Field(const base::DictValue&, const char*, int) { return {}; }
namespace ardiacore::desktop_favicons {
bool ValidLinkUpdate(const std::string&) { return true; }
}
namespace page_theme {
struct Sample { int color, source; };
Sample ReadReport(const std::string*, const std::string*, bool) { return {1, 2}; }
}
namespace ardia::desktop { using DesktopTabThemeSample = page_theme::Sample; }
struct TabState {
  std::string received;
  static TabState* FromWebContents(content::WebContents*) { static TabState tab; return &tab; }
  void Send(const char* kind, const base::DictValue&) { received = kind; }
  void SetSampledTheme(std::optional<page_theme::Sample>, int) { received = "theme"; }
};
struct PageLinks {
  std::set<int> frames_;
  bool current, pushed = false, synced = false, configured = false;
  int peek = 0, new_tab = 0;
  void Heard(content::RenderFrameHost*, const std::string&);
  void NoteReportForTest(const std::string&, const std::string&, const char*) {}
  void PeekLink(const base::DictValue&, int id, bool primary) { assert(primary == (id == 2)); peek = id; }
  void NoteNewTabLink(const base::DictValue&, int token) { new_tab = token; }
  void FrameCommitted(content::RenderFrameHost*, bool);
  bool ConfigCurrent() { return current; }
  int ConfigJson() { return 42; }
  void PushConfig() { pushed = true; }
  void SyncAllFrames(bool rebind) { synced = rebind; }
  PageLinks* AgentFor(content::RenderFrameHost* frame) { return ScriptableDocument(frame) ? this : nullptr; }
  void Configure(int json) { configured = json == 42; }
  content::WebContents& GetWebContents() { return content::tab; }
};
${method(session, "void PageLinks::FrameCommitted(")}
${method(links, "void PageLinks::Heard(")}
void CheckReports(content::RenderFrameHost& frame, bool allowed, bool primary) {
  PageLinks links{{}, true};
  auto& received = TabState::FromWebContents(&content::tab)->received;
  received.clear();
  base::JSONReader::reads = 0;
  links.Heard(&frame, "peek");
  assert(links.peek == (allowed ? frame.GetGlobalId() : 0) && !links.new_tab);
  links.Heard(&frame, "newTabLink");
  assert(links.new_tab == (allowed ? frame.GetGlobalFrameToken() : 0));
  links.Heard(&frame, "faviconLinks");
  assert(received == (primary ? "favicon" : ""));
  links.Heard(&frame, "theme");
  assert(received == (primary ? "theme" : ""));
  assert(base::JSONReader::reads == (allowed ? 4 : 0));
}
int main() {
  static content::RenderFrameHost main{&main, 1, {1}, {1}, true, true, false, false};
  content::tab.main = &main;
  for (bool activated : {false, true}) {
    main.activated = activated;
    CheckReports(main, true, true);
  }
  for (int bits = 0; bits < 512; ++bits) {
    auto flag = [bits](int n) { return (bits & (1 << n)) != 0; };
    for (int site : {0, 1, 2}) for (int scheme : {0, 1, 2}) {
      content::RenderFrameHost child{flag(0) ? &main : nullptr, flag(1) ? 1 : 2,
          {scheme}, {site}, flag(2), flag(3), flag(4), flag(5)};
      const bool valid = flag(2) && flag(3) && !flag(4) && scheme != 0;
      const bool remote_ok = flag(0) && !flag(5) && site == 1 && scheme == 1 && flag(8);
      main.origin.site = flag(8) ? 1 : 0;
      const bool allowed = valid && (flag(1) || remote_ok);
      assert(ScriptableDocument(&child) == allowed);
      PageLinks links{{1}, flag(6)};
      links.FrameCommitted(&child, flag(7));
      assert(links.synced == flag(7));
      assert(links.pushed == (!flag(7) && allowed && !flag(6)));
      assert(links.configured == (!flag(7) && allowed && flag(6) && !flag(1)));
      for (bool activated : {false, true}) for (bool parent : {false, true}) {
        child.activated = activated;
        main.activated = parent;
        CheckReports(child, allowed && (flag(1) || activated), false);
      }
    }
  }
}`;
  const dir = mkdtempSync(join(tmpdir(), "ardia-frame-links-"));
  try {
    const source = join(dir, "frames.cc");
    const binary = join(dir, "frames");
    writeFileSync(source, code);
    execFileSync(process.env.CXX ?? "c++", ["-std=c++20", "-Wall", "-Wextra", "-Werror", source, "-o", binary]);
    execFileSync(binary, [], { cwd: dir });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("remote link input needs browser configuration in the sending frame", () => {
  const prepare = method(agent, "static void PrepareSubframe(", "  ");
  assert.doesNotMatch(prepare, /!top->IsWebLocalFrame\(\)\) return/);
  assert.match(prepare, /top->IsWebLocalFrame\(\)\s*\?\s*content::RenderFrame::FromWebFrame/);
  assert.match(prepare, /cfg = agent->pending_config_json_[\s\S]*if \(cfg.empty\(\) && \(!top_agent \|\| top_agent->context_.IsEmpty\(\)\)\) return;[\s\S]*agent->Install\(true\)/);
  assert.match(method(session, "void PageLinks::BindWinPageHost("), /!ScriptableDocument\(frame\)[\s\S]*receivers_->Bind/);
});
