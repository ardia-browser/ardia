import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { extname, join } from "node:path";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";

const PATCH_NAME = "chromium-back-to-opener-deferred-activation.patch";
const ENGINE_SOURCE_ROOTS = [
  "engine/chromium/src",
  "engine/core/src",
  "engine/desktop/src",
  "engine/linux/src",
  "engine/windows/src",
];
const SOURCE_EXTENSIONS = new Set([".cc", ".mm", ".h"]);
const TAB_STRIP_MUTATORS =
  /\b(ActivateTab|ActivateTabAt|CloseWebContents|CloseWebContentsAt|CloseAllTabs|DetachAndDeleteWebContentsAt|DetachTabWithReasonAt|DetachWebContentsAt|MoveWebContentsAt|AddTab|InsertWebContentsAt|SetTabPinned)\s*\(/;

function collectSources(dir, out) {
  let entries;
  try {
    entries = readdirSync(dir);
  } catch {
    return;
  }
  for (const name of entries) {
    if (name === "tests") continue;
    const full = join(dir, name);
    const stat = statSync(full);
    if (stat.isDirectory()) {
      collectSources(full, out);
    } else if (SOURCE_EXTENSIONS.has(extname(name))) {
      out.push(full);
    }
  }
}

function matchingBrace(text, openIndex) {
  let depth = 0;
  let i = openIndex;
  while (i < text.length) {
    const ch = text[i];
    const next = text[i + 1];
    if (ch === "/" && next === "/") {
      i += 2;
      while (i < text.length && text[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "/" && next === "*") {
      i += 2;
      while (i < text.length && !(text[i] === "*" && text[i + 1] === "/")) i += 1;
      i += 2;
      continue;
    }
    if (ch === '"' || ch === "'") {
      const quote = ch;
      i += 1;
      while (i < text.length) {
        if (text[i] === "\\") {
          i += 2;
          continue;
        }
        if (text[i] === quote) {
          i += 1;
          break;
        }
        i += 1;
      }
      continue;
    }
    if (ch === "{") depth += 1;
    else if (ch === "}") {
      depth -= 1;
      if (depth === 0) return i;
    }
    i += 1;
  }
  return -1;
}

function stripPostTaskLambdas(body) {
  let out = body;
  const postTaskCall = /PostTask\s*\(/g;
  while (true) {
    const match = postTaskCall.exec(out);
    if (!match) break;
    let depth = 0;
    let end = -1;
    for (let i = match.index + match[0].length - 1; i < out.length; i += 1) {
      if (out[i] === "(") depth += 1;
      else if (out[i] === ")") {
        depth -= 1;
        if (depth === 0) {
          end = i;
          break;
        }
      }
    }
    if (end < 0) break;
    out = out.slice(0, match.index) + "PostTask()" + out.slice(end + 1);
    postTaskCall.lastIndex = match.index + "PostTask()".length;
  }
  return out;
}

test("back_to_opener defers opener activation outside TabStripModel reentrancy (#20226)", () => {
  assert.match(read("engine/patches/series"), new RegExp(`^chromium ${PATCH_NAME}$`, "m"));
  assert.ok(read("engine/windows/accepted-patches.txt").split("\n").includes(PATCH_NAME));

  const added = read(`engine/patches/${PATCH_NAME}`)
    .split("\n")
    .filter((line) => /^\+(?!\+\+ )/.test(line))
    .map((line) => line.slice(1))
    .join("\n");

  const helperStart = added.indexOf("void ActivateOpenerIfUnchanged(");
  const observerStart = added.indexOf("if (!opener_web_contents || opener_web_contents->IsBeingDestroyed()) {");
  assert.ok(helperStart >= 0 && observerStart > helperStart);

  const helper = added.slice(helperStart, observerStart);
  const observer = added.slice(observerStart);

  assert.match(helper, /IsBeingDestroyed\(\)/);
  assert.match(helper, /closing_all\(\)/);
  assert.match(helper, /ContainsIndex\(/);
  assert.match(helper, /GetActiveWebContents\(\)/);
  assert.match(helper, /active_index\(\)\s*!=\s*opener_index/);

  assert.match(observer, /SequencedTaskRunner::HasCurrentDefault\(\)/);
  assert.match(observer, /SequencedTaskRunner::GetCurrentDefault\(\)->PostTask\(/);
  assert.doesNotMatch(observer, /\bActivateTab(?:At)?\s*\(/);
});

test("no WebContentsDestroyed override in engine sources mutates TabStripModel synchronously (#20226)", () => {
  const files = [];
  for (const rel of ENGINE_SOURCE_ROOTS) {
    collectSources(join(root, rel), files);
  }
  const violations = [];
  const pattern = /\bWebContentsDestroyed\s*\([^)]*\)[^{;]*\{/g;
  for (const file of files) {
    const text = readFileSync(file, "utf8");
    pattern.lastIndex = 0;
    while (true) {
      const match = pattern.exec(text);
      if (!match) break;
      const open = text.indexOf("{", match.index);
      const close = matchingBrace(text, open);
      if (close < 0) break;
      const body = stripPostTaskLambdas(text.slice(open, close + 1));
      const hit = body.match(TAB_STRIP_MUTATORS);
      if (hit) {
        violations.push(`${file.slice(root.length + 1)}: calls ${hit[1]} synchronously in WebContentsDestroyed`);
      }
      pattern.lastIndex = close + 1;
    }
  }
  assert.deepEqual(violations, []);
});
