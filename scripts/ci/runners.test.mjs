import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../../", import.meta.url));
const WORKFLOWS = join(REPO, ".github/workflows");
const BLACKSMITH = /^blacksmith-(2|4|8|16|32)vcpu-ubuntu-2404(-arm)?$|^blacksmith-(6|12)vcpu-macos-(latest|27|26|15)$/;
const GITHUB_WINDOWS = new Set(["windows-latest", "windows-11-arm"]);
const VOUCH_GATE_RUNNER = "ubuntu-latest";

function workflows() {
  return readdirSync(WORKFLOWS)
    .filter((name) => name.endsWith(".yml"))
    .map((name) => ({ name, text: readFileSync(join(WORKFLOWS, name), "utf8").replace(/\r\n/g, "\n") }));
}

function runnerLabels(text) {
  const labels = [];
  for (const [, value] of text.matchAll(/^\s+runs-on: (.+)$/gm)) {
    if (value === "${{ matrix.runner }}") continue;
    const chosen = [...value.matchAll(/(?:&&|\|\|)\s*'([^']+)'/g)].map(([, label]) => label);
    labels.push(...(value.trim().startsWith("${{") && chosen.length ? chosen : [value.trim()]));
  }
  for (const [, value] of text.matchAll(/\brunner: ([a-z0-9.-]+)/g)) labels.push(value);
  return labels;
}

function jobBlocks(text) {
  return [...text.matchAll(/^ {2}[A-Za-z0-9_-]+:\n(?:(?: {4}.*)?\n)*/gm)].map(([block]) => ({ block, vouchGate: block.includes("vouch.gate(") }));
}

test("every job runs on Blacksmith, except Windows and the vouch gates, which stay on GitHub", () => {
  const seen = new Set();
  let gates = 0;
  for (const { name, text } of workflows()) {
    const blocks = jobBlocks(text);
    assert.equal(blocks.flatMap(({ block }) => runnerLabels(block)).length, runnerLabels(text).length, `${name}'s runners all sit inside a job`);
    for (const { block, vouchGate } of blocks) {
      const labels = runnerLabels(block);
      if (vouchGate) {
        gates += 1;
        assert.deepEqual(labels, [VOUCH_GATE_RUNNER], `${name}'s vouch gate runs on GitHub's free ${VOUCH_GATE_RUNNER}`);
        continue;
      }
      for (const label of labels) {
        seen.add(label);
        assert.ok(BLACKSMITH.test(label) || GITHUB_WINDOWS.has(label), `${name} runs on ${label}, which is neither a Blacksmith label nor a GitHub Windows one`);
      }
    }
  }
  assert.ok(gates >= 12, "the scan finds every vouch gate");
  assert.ok(seen.has("blacksmith-2vcpu-ubuntu-2404") && seen.has("blacksmith-12vcpu-macos-27") && seen.has("windows-latest"), "the scan finds the workflows' labels");
});

test("a runner chosen by an expression is read as each label it can pick", () => {
  assert.deepEqual(runnerLabels("    runs-on: ${{ inputs.runner == 'ubuntu' && 'blacksmith-8vcpu-ubuntu-2404' || 'blacksmith-12vcpu-macos-27' }}\n"), ["blacksmith-8vcpu-ubuntu-2404", "blacksmith-12vcpu-macos-27"]);
  assert.deepEqual(runnerLabels("    runs-on: ${{ inputs.runner == 'mac' && 'macos-latest' || 'blacksmith-2vcpu-ubuntu-2404' }}\n"), ["macos-latest", "blacksmith-2vcpu-ubuntu-2404"]);
  assert.deepEqual(runnerLabels("    runs-on: ${{ inputs.runner }}\n"), ["${{ inputs.runner }}"]);
});

test("a matrix runner names its label in the matrix", () => {
  for (const { name, text } of workflows()) {
    if (!text.includes("runs-on: ${{ matrix.runner }}")) continue;
    assert.ok(/\brunner: [a-z0-9.-]+/.test(text), `${name} picks its runner from a matrix without listing one`);
  }
});

test("no workflow routes jobs to Boat or reads its settings", () => {
  for (const { name, text } of workflows()) {
    assert.ok(!/boat/i.test(text), `${name} still mentions Boat`);
  }
});
