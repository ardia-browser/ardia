import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const vetoPath = "../../../engine/ardiacore/src/ardia/core/ac_discard_veto.mm";
const vetoHeaderPath = "../../../engine/ardiacore/src/ardia/core/ac_discard_veto.h";
const idleProfilesPath = "../../../engine/ardiacore/src/ardia/core/ardiacore_engine_idle_profiles.mm";
const buildSpecPath = "../../../spec/engine/build.md";
const flat = (text) => text.replace(/\s+/g, " ");

const between = (text, start, end) => {
  const from = text.indexOf(start);
  assert.ok(from >= 0, `missing: ${start}`);
  const to = text.indexOf(end, from + start.length);
  assert.ok(to > from, `missing: ${end}`);
  return text.slice(from, to);
};

test("macOS beforeunload discard veto requires sticky user activation on the frame", () => {
  const veto = read(vetoPath);
  const header = read(vetoHeaderPath);
  const idleProfiles = read(idleProfilesPath);
  const spec = read(buildSpecPath);

  assert.ok(
    header.includes("bool HasActiveBeforeUnloadHandler(content::WebContents* contents);"),
    "ac_discard_veto.h declares HasActiveBeforeUnloadHandler",
  );

  const fn = flat(
    between(
      veto,
      "bool HasActiveBeforeUnloadHandler(content::WebContents* contents) {",
      "std::vector<DiscardVeto> DiscardVetoesFor(",
    ),
  );
  assert.ok(fn.includes("frame->IsRenderFrameLive()"), "checks frame liveness");
  assert.ok(fn.includes("frame->HasStickyUserActivation()"), "requires sticky user activation");
  assert.ok(
    fn.includes("SuddenTerminationDisablerType::kBeforeUnloadHandler") ||
      fn.includes("SuddenTerminationDisablerType:: kBeforeUnloadHandler"),
    "checks beforeunload sudden termination disabler",
  );

  const discardVetoes = flat(
    between(
      veto,
      "std::vector<DiscardVeto> DiscardVetoesFor(content::WebContents* contents) {",
      "std::vector<bool> SetCliHeldTabs(",
    ),
  );
  assert.ok(
    discardVetoes.includes("HasActiveBeforeUnloadHandler(contents)"),
    "DiscardVetoesFor calls HasActiveBeforeUnloadHandler",
  );

  const idleBody = flat(
    between(
      idleProfiles,
      "bool SleepsOrCanSleep(content::WebContents* contents, bool sleep) {",
      "auto* unit =",
    ),
  );
  assert.ok(
    idleProfiles.includes('#include "ardia/core/ac_discard_veto.h"'),
    "ardiacore_engine_idle_profiles.mm includes ac_discard_veto.h",
  );
  assert.ok(
    idleBody.includes("ardiacore::HasActiveBeforeUnloadHandler(contents)"),
    "idle profile check uses HasActiveBeforeUnloadHandler",
  );
  assert.ok(
    !idleBody.includes("NeedToFireBeforeUnload()"),
    "idle profile check no longer vetoes on bare NeedToFireBeforeUnload()",
  );

  const row = spec.split("\n").find((line) => line.includes("`chromium-embedder-discard-veto.patch`")) ?? "";
  assert.ok(row.includes("sticky user activation"), "spec/engine/build.md documents sticky user activation");
});

test("compiled HasActiveBeforeUnloadHandler distinguishes untouched, ad-iframe, dead, and interacted frames", () => {
  const veto = read(vetoPath);
  const fn = between(
    veto,
    "bool HasActiveBeforeUnloadHandler(content::WebContents* contents) {",
    "std::vector<DiscardVeto> DiscardVetoesFor(",
  );

  const dir = mkdtempSync(join(tmpdir(), "ardia-beforeunload-veto-"));
  try {
    const src = join(dir, "test.cc");
    const bin = join(dir, "test");
    writeFileSync(
      src,
      `
#include <cassert>
#include <functional>
#include <vector>

namespace blink::mojom {
enum class SuddenTerminationDisablerType {
  kBeforeUnloadHandler,
};
}

namespace content {
class RenderFrameHost {
 public:
  bool live = true;
  bool sticky_activation = false;
  bool before_unload = false;
  std::vector<RenderFrameHost*> children;

  bool IsRenderFrameLive() const { return live; }
  bool HasStickyUserActivation() const { return sticky_activation; }
  bool GetSuddenTerminationDisablerState(
      blink::mojom::SuddenTerminationDisablerType type) const {
    return type == blink::mojom::SuddenTerminationDisablerType::kBeforeUnloadHandler &&
           before_unload;
  }

  void ForEachRenderFrameHost(std::function<void(RenderFrameHost*)> fn) {
    fn(this);
    for (RenderFrameHost* child : children) {
      child->ForEachRenderFrameHost(fn);
    }
  }
};

class WebContents {
 public:
  RenderFrameHost* main_frame = nullptr;
  RenderFrameHost* GetPrimaryMainFrame() const { return main_frame; }
};
}

${fn}

int main() {
  assert(!HasActiveBeforeUnloadHandler(nullptr));

  content::RenderFrameHost untouched_main;
  untouched_main.before_unload = true;
  content::WebContents untouched_tab{&untouched_main};
  assert(!HasActiveBeforeUnloadHandler(&untouched_tab));

  content::RenderFrameHost active_main;
  active_main.sticky_activation = true;
  active_main.before_unload = true;
  content::WebContents active_tab{&active_main};
  assert(HasActiveBeforeUnloadHandler(&active_tab));

  content::RenderFrameHost main_with_ad;
  main_with_ad.sticky_activation = true;
  main_with_ad.before_unload = false;
  content::RenderFrameHost untouched_ad;
  untouched_ad.sticky_activation = false;
  untouched_ad.before_unload = true;
  main_with_ad.children.push_back(&untouched_ad);
  content::WebContents ad_tab{&main_with_ad};
  assert(!HasActiveBeforeUnloadHandler(&ad_tab));

  content::RenderFrameHost main_with_editor;
  main_with_editor.sticky_activation = true;
  main_with_editor.before_unload = false;
  content::RenderFrameHost active_child;
  active_child.sticky_activation = true;
  active_child.before_unload = true;
  main_with_editor.children.push_back(&active_child);
  content::WebContents child_tab{&main_with_editor};
  assert(HasActiveBeforeUnloadHandler(&child_tab));

  content::RenderFrameHost dead_main;
  dead_main.live = false;
  dead_main.sticky_activation = true;
  dead_main.before_unload = true;
  content::WebContents dead_tab{&dead_main};
  assert(!HasActiveBeforeUnloadHandler(&dead_tab));

  return 0;
}
`,
    );
    execFileSync("clang++", ["-std=c++20", "-Wall", "-Wextra", "-Werror", src, "-o", bin], {
      stdio: "pipe",
    });
    execFileSync(bin, [], { stdio: "pipe" });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
