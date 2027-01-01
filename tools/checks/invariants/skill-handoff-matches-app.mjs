import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

const constNumber = (path, name) => {
  const match = new RegExp(`\\bconst ${name}(?:\\s*:\\s*[\\w]+)?\\s*=\\s*(\\d+)`).exec(read(path));
  assert.ok(match, `${path} declares ${name}`);
  return Number(match[1]);
};

const handoffOutcomes = () => {
  const source = read("crates/app/src/handoff.rs");
  const start = source.indexOf("impl Outcome {");
  assert.ok(start >= 0, "crates/app/src/handoff.rs implements Outcome");
  const body = source.slice(start, source.indexOf("\n}\n", start) + 2);
  const words = [...body.matchAll(/Outcome::\w+\s*=>\s*"([^"]+)"/g)].map((match) => match[1]);
  assert.ok(words.length >= 4, "Outcome::word lists every handoff outcome");
  return words;
};

const handoffProblems = (skill, automation, limits) => {
  const problems = [];
  if (!skill.includes("ardia call tabs.handoff")) problems.push("SKILL.md must point to ardia call tabs.handoff");
  if (!automation.includes("## Hand a tab to the user")) problems.push("references/automation.md must include ## Hand a tab to the user");
  if (!automation.includes("ardia browse tab list --json")) problems.push("references/automation.md must show ardia browse tab list --json");
  if (!automation.includes("ardia call tabs.challenge -p tab=<appTabId>")) problems.push("references/automation.md must show ardia call tabs.challenge -p tab=<appTabId>");
  if (!automation.includes(`${limits.callTimeout} s`)) problems.push(`references/automation.md must mention ardia call's ${limits.callTimeout} s default timeout`);
  if (!automation.includes(`${limits.maxText} characters`)) problems.push(`references/automation.md must mention the ${limits.maxText} characters limit`);
  for (const outcome of limits.outcomes) {
    if (!automation.includes(`\`${outcome}\``)) problems.push(`references/automation.md must list outcome \`${outcome}\``);
  }
  const calls = automation
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.startsWith("ardia call tabs.handoff"));
  if (calls.length === 0) problems.push("references/automation.md must include an ardia call tabs.handoff example");
  for (const line of calls) {
    if (!line.includes("-p tab=<appTabId>")) problems.push(`tabs.handoff example must pass -p tab=<appTabId>: ${line}`);
    const secondsMatch = /-p seconds:=(\d+)/u.exec(line);
    const seconds = secondsMatch ? Number(secondsMatch[1]) : limits.defaultSeconds;
    if (!Number.isInteger(seconds) || seconds < 1 || seconds > limits.maxSeconds) {
      problems.push(`tabs.handoff seconds (${seconds}) must be between 1 and ${limits.maxSeconds}: ${line}`);
    }
    const timeoutMatch = /--timeout (\d+)/u.exec(line);
    if (!timeoutMatch) {
      problems.push(`tabs.handoff example must pass --timeout above ${seconds}s: ${line}`);
    } else {
      const timeout = Number(timeoutMatch[1]);
      if (!(timeout > seconds)) problems.push(`tabs.handoff --timeout (${timeout}) must be greater than seconds (${seconds}): ${line}`);
      if (timeout > limits.maxCallTimeout) problems.push(`tabs.handoff --timeout (${timeout}) exceeds ardia call MAX_TIMEOUT (${limits.maxCallTimeout}): ${line}`);
    }
  }
  return problems;
};

test("the agent skill documents tabs.handoff in agreement with the app and CLI limits", () => {
  const limits = {
    defaultSeconds: constNumber("crates/app/src/handoff.rs", "DEFAULT_SECONDS"),
    maxSeconds: constNumber("crates/app/src/handoff.rs", "MAX_SECONDS"),
    maxText: constNumber("crates/app/src/control_ops/handoff.rs", "MAX_TEXT"),
    callTimeout: constNumber("plugins/cli/ts/src/control.ts", "CALL_TIMEOUT"),
    maxCallTimeout: constNumber("plugins/cli/ts/src/call-cli.ts", "MAX_TIMEOUT"),
    outcomes: handoffOutcomes(),
  };
  const skill = read("plugins/cli/ts/assets/skill/SKILL.md");
  const automation = read("plugins/cli/ts/assets/skill/references/automation.md");
  assert.deepEqual(handoffProblems(skill, automation, limits), []);
});

test("the handoff skill invariant rejects missing timeout, short timeout, over-cap timeout, and session tab ids", () => {
  const limits = {
    defaultSeconds: 300,
    maxSeconds: 600,
    maxText: 200,
    callTimeout: 30,
    maxCallTimeout: 600,
    outcomes: ["done", "cancelled", "timeout", "closed"],
  };
  const validSkill = "Use `ardia call tabs.handoff`.";
  const baseDoc = (cmd) =>
    [
      "## Hand a tab to the user",
      "ardia browse tab list --json",
      "ardia call tabs.challenge -p tab=<appTabId> --json",
      cmd,
      "30 s default, up to 200 characters, `done`, `cancelled`, `timeout`, `closed`.",
    ].join("\n");
  assert.deepEqual(
    handoffProblems(validSkill, baseDoc('ardia call tabs.handoff -p tab=<appTabId> -p reason="Sign in" -p seconds:=300 --timeout 320 --json'), limits),
    [],
  );
  assert.ok(handoffProblems("no handoff", baseDoc('ardia call tabs.handoff -p tab=<appTabId> -p seconds:=300 --timeout 320'), limits).length > 0);
  assert.ok(handoffProblems(validSkill, baseDoc('ardia call tabs.handoff -p tab=t4 -p seconds:=300 --timeout 320'), limits).length > 0);
  assert.ok(handoffProblems(validSkill, baseDoc('ardia call tabs.handoff -p tab=<appTabId> -p seconds:=300'), limits).length > 0);
  assert.ok(handoffProblems(validSkill, baseDoc('ardia call tabs.handoff -p tab=<appTabId> -p seconds:=300 --timeout 300'), limits).length > 0);
  assert.ok(handoffProblems(validSkill, baseDoc('ardia call tabs.handoff -p tab=<appTabId> -p seconds:=600 --timeout 620'), limits).length > 0);
});
