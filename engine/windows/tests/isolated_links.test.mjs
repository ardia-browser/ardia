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

test("a newly committed isolated sibling gets link settings before its first click", () => {
  const code = `
#include <cassert>
#include <set>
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
  bool IsActive() const { return active; }
  bool IsRenderFrameLive() const { return live; }
  bool IsErrorDocument() const { return error; }
  bool IsNestedWithinFencedFrame() const { return fenced; }
  int GetProcess() const { return process; }
  int GetGlobalId() const { return 1; }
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
struct PageLinks {
  std::set<int> frames_;
  bool current, pushed = false, synced = false, configured = false;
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
int main() {
  static content::RenderFrameHost main{&main, 1, {1}, {1}, true, true, false, false};
  content::tab.main = &main;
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

test("remote link input needs browser configuration and activation in the sending frame", () => {
  const prepare = method(agent, "static void PrepareSubframe(", "  ");
  assert.doesNotMatch(prepare, /!top->IsWebLocalFrame\(\)\) return/);
  assert.match(prepare, /top->IsWebLocalFrame\(\)\s*\?\s*content::RenderFrame::FromWebFrame/);
  assert.match(prepare, /cfg = agent->pending_config_json_[\s\S]*if \(cfg.empty\(\) && \(!top_agent \|\| top_agent->context_.IsEmpty\(\)\)\) return;[\s\S]*agent->Install\(true\)/);
  assert.match(method(session, "void PageLinks::BindWinPageHost("), /!ScriptableDocument\(frame\)[\s\S]*receivers_->Bind/);
  assert.match(method(links, "void PageLinks::Heard("), /!frame->HasTransientUserActivation\(\)[\s\S]*return;[\s\S]*JSONReader::ReadDict/);
});
