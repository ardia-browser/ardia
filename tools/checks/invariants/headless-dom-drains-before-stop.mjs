import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";
import { codeOnly } from "../../../scripts/lib/js-code.mjs";

const braceBlock = (text, open) => {
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    if (text[i] === "{") depth += 1;
    else if (text[i] === "}" && --depth === 0) return text.slice(open, i + 1);
  }
  return text.slice(open);
};

const stripOutcomeGuardedStop = (body) =>
  body
    .replace(/\bif\s*\(\s*outcome\s*\)\s*\{[^{}]*\}/g, "")
    .replace(/\bif\s*\(\s*outcome\s*\)\s*[^;{}\n]+;/g, "");

const exitStopsBeforeOutcome = (source) => {
  const masked = codeOnly(source);
  const issues = [];
  for (const match of masked.matchAll(/\.on\(\s*["']\s*["']\s*,|\.once\(\s*["']\s*["']\s*,/g)) {
    const rawEvent = source.slice(match.index, match.index + match[0].length);
    if (!/\(\s*["']exit["']\s*,/.test(rawEvent)) continue;
    const open = masked.indexOf("{", match.index + match[0].length);
    if (open === -1) continue;
    const body = braceBlock(masked, open);
    const unguarded = stripOutcomeGuardedStop(body);
    if (/\b(?:stopChild|stopTree|stop)\s*\(|\bprocess\.kill\s*\(/.test(unguarded)) {
      issues.push("exit-stops-before-drain");
    }
    if (!/\bdrainMs\b/.test(body)) {
      issues.push("exit-missing-drain-window");
    }
  }
  return [...new Set(issues)];
};

const directChromiumDumpDom = (source) => {
  const hasChromium = /\bCHROMIUM\b/.test(codeOnly(source));
  const hasDumpDomFlag = /["']--dump-dom["']/.test(source);
  if (!hasChromium || !hasDumpDomFlag) return [];
  const code = codeOnly(source);
  const issues = [];
  if (!/\bdumpDom\s*\(/.test(code)) issues.push("missing-dumpDom-helper");
  if (!/\bdumpEnd\s*\(/.test(code)) issues.push("missing-dumpEnd-marker");
  return issues;
};

test("dumpDom waits for stdout/stderr forwarders to drain before stopping the process group on exit (#20878)", () => {
  assert.deepEqual(
    exitStopsBeforeOutcome(`
child.on("exit", (code, signal) => {
  exited = { code, signal };
  clearTimer(deadline);
  stopChild();
  if (!outcome) later(drainMs, () => outcome || decide());
});
`),
    ["exit-stops-before-drain"],
  );
  assert.deepEqual(
    exitStopsBeforeOutcome(`
child.on("exit", (code, signal) => {
  exited = { code, signal };
  if (!outcome) stop(child, { profile });
  later(drainMs, () => outcome || decide());
});
`),
    ["exit-stops-before-drain"],
  );
  assert.deepEqual(
    exitStopsBeforeOutcome(`
child.once("exit", () => {
  process.kill(-child.pid, "SIGKILL");
});
`),
    ["exit-stops-before-drain", "exit-missing-drain-window"],
  );
  assert.deepEqual(
    exitStopsBeforeOutcome(`
child.on("exit", (code, signal) => {
  exited = { code, signal };
  clearTimer(deadline);
  if (outcome) stopChild();
  else later(drainMs, () => outcome || decide());
});
`),
    [],
  );
  assert.deepEqual(
    exitStopsBeforeOutcome(`
child.on("exit", (code, signal) => {
  exited = { code, signal };
  clearTimer(deadline);
  if (outcome) {
    stopChild();
  } else {
    later(drainMs, () => outcome || decide());
  }
});
`),
    [],
  );
  const source = read("engine/tests/headless-dom.mjs");
  assert.match(source, /child\.on\("exit",/);
  assert.deepEqual(
    exitStopsBeforeOutcome(source),
    [],
    "engine/tests/headless-dom.mjs must not stop the process group in child.on('exit') before outcome is decided, or Linux google-chrome's exec-cat pipe forwarder is SIGKILLed before flushing stdout",
  );
});

test("every Chromium --dump-dom test uses dumpDom and dumpEnd from headless-dom.mjs (#20878)", () => {
  assert.deepEqual(
    directChromiumDumpDom('import { CHROMIUM } from "./lib/test-chromium.mjs";\nexecFileSync(CHROMIUM, ["--headless", "--dump-dom", url]);'),
    ["missing-dumpDom-helper", "missing-dumpEnd-marker"],
  );
  assert.deepEqual(
    directChromiumDumpDom('import { CHROMIUM } from "./lib/test-chromium.mjs";\nconst dom = await dumpDom(CHROMIUM, ["--headless", "--dump-dom", url], { marker: "</html>" });'),
    ["missing-dumpEnd-marker"],
  );
  assert.deepEqual(
    directChromiumDumpDom('import { CHROMIUM } from "./lib/test-chromium.mjs";\nconst end = dumpEnd();\nconst dom = await dumpDom(CHROMIUM, ["--headless", "--dump-dom", url], { marker: end.marker });'),
    [],
  );
  assert.deepEqual(
    directChromiumDumpDom('for (const flags of [["--headless", "--dump-dom"]]) assert.ok(flags.length);'),
    [],
  );
  const tests = execFileSync("git", ["ls-files", "*.test.mjs", "*.test.cjs", "*.test.js", "*.test.ts"], { cwd: root, encoding: "utf8" })
    .split("\n")
    .filter(Boolean);
  assert.ok(tests.includes("scripts/find-replace-page.test.mjs"));
  const offenders = tests.flatMap((path) => directChromiumDumpDom(read(path)).map((issue) => `${path}:${issue}`));
  assert.deepEqual(offenders, [], "route every Chromium --dump-dom test through dumpDom + dumpEnd in engine/tests/headless-dom.mjs");
});
