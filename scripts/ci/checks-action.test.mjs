import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { STUCK } from "../lib/stuck.mjs";
import { readYaml } from "./workflows.mjs";

const CONTRACTS = "node --test .github/land/*.test.cjs .github/vouch/*.test.cjs .github/cla/*.test.cjs .github/stale/*.test.cjs .github/quota/*.test.cjs";
const POOLED = [
  "tools/checks/lint-patterns.sh --test",
  "node tools/checks/lint-render-reach.mjs",
  "node --test tools/checks/conventions/conventions.test.mjs tools/checks/security/boundaries.test.mjs",
  "scripts/ci/desktop.sh invariants",
  "python3 -m unittest engine/scripts/tests/test_patch_lifecycle_check.py",
  "python3 -IB engine/scripts/patch-lifecycle-check.py",
  "python3 -IB engine/patches/build/tests/test_patch_docs.py",
  "python3 -m unittest crates/import-core/tests/linux-update/test_linux_update.py crates/import-core/tests/windows-update/test_windows_update.py",
  "pnpm exec tsrs -p spec/data",
  'node --test "spec/data/*.test.ts" integrations/raycast/src/scripts.test.ts',
  'node --test "plugins/pdf-viewer/test/*.test.ts" plugins/kitchen-sink/test/sink.test.ts engine/desktop/tests/media_command_script.test.mjs',
  'node --test "apps/site/server/test/*.test.mjs"',
  'node --test "apps/videos/scripts/features/*.test.mjs"',
  '(cd apps/dashboard && node --import ./test-resolve.mjs --test "src/**/*.test.ts")',
  "(cd apps/dashboard/pipeline && python3 -m unittest test_attention test_lead_metrics)",
  "node --test crates/app/src/translate/pageTranslator.test.mjs infra/vault/test/*.test.mjs",
  "node --test plugins/cloud-vault/test/*.test.ts plugins/opencode-sidechat/test/*.test.ts plugins/zen-tiling-shell/test/*.test.ts",
  "python3 -m unittest discover -s plugins/cli/bench/harness",
  "python3 scripts/build/linux/linux_formats_test.py",
  "python3 scripts/ci/metal-inputs.test.py",
  "python3 scripts/ci/mobile-lock-hash.test.py",
  "python3 scripts/ci/plan.test.py",
  "python3 scripts/ci/test-runner.test.py",
  "python3 scripts/mobile/phonon/phonon-notices.test.py",
  "python3 crates/import-core/tests/test_check_exports.py",
  'c++ -std=c++20 -Wall -Werror engine/tests/prerender-posts.test.cc -o "$RUNNER_TEMP/prerender-posts"',
  '"$RUNNER_TEMP/prerender-posts"',
  "pnpm -r --if-present run typecheck",
  "pnpm -r --if-present run test",
];
const ORDERED = [
  ["pnpm exec tsrs -p spec/data", 'node --test "spec/data/*.test.ts" integrations/raycast/src/scripts.test.ts'],
  ["pnpm -r --if-present run typecheck", "pnpm -r --if-present run test"],
  ['c++ -std=c++20 -Wall -Werror engine/tests/prerender-posts.test.cc -o "$RUNNER_TEMP/prerender-posts"', '"$RUNNER_TEMP/prerender-posts"'],
];
const LONGEST = [
  "python3 -m unittest crates/import-core/tests/linux-update/test_linux_update.py crates/import-core/tests/windows-update/test_windows_update.py",
  "python3 -m unittest discover -s plugins/cli/bench/harness",
  "tools/checks/lint-patterns.sh --test",
  "python3 scripts/ci/test-runner.test.py",
];
const LANE = /^launch (\S+) bash -ec '\n([^']*)\n'\n/gm;

const { steps } = readYaml("../actions/checks/action.yml").runs;
const at = (name) => steps.findIndex((step) => step.name === name);
const pool = steps[at("Repository checks")];
const lanesOf = (run) => [...run.matchAll(LANE)].map(([, name, body]) => ({ name, commands: body.split("\n") }));
const lanes = lanesOf(pool.run);

function problems(run) {
  const found = lanesOf(run);
  const commands = found.flatMap((lane) => lane.commands);
  const laneOf = (command) => found.findIndex((lane) => lane.commands.includes(command));
  return [
    ...POOLED.filter((command) => commands.filter((other) => other === command).length !== 1).map((command) => `not in exactly one lane: ${command}`),
    ...ORDERED.filter(([first, then]) => laneOf(first) !== laneOf(then) || commands.indexOf(first) > commands.indexOf(then)).map(([first]) => `out of order: ${first}`),
    ...(new Set(LONGEST.map(laneOf)).size < LONGEST.length ? ["the longest checks share a lane"] : []),
    ...(new Set(found.map((lane) => lane.name)).size < found.length ? ["two lanes share a name"] : []),
  ];
}

test("every repository check runs once, in a parallel lane, after what it depends on", () => {
  assert.equal(pool.if, undefined);
  assert.deepEqual(problems(pool.run), []);
});

test("a dropped, serial or reordered check is reported", () => {
  for (const command of POOLED) {
    assert.ok(problems(pool.run.replace(`\n${command}\n`, "\ntrue\n")).includes(`not in exactly one lane: ${command}`), command);
  }
  const serial = pool.run.replace(LANE, (_, name, body) => `${body}\n`);
  assert.equal(problems(serial).filter((problem) => problem.startsWith("not in exactly one lane")).length, POOLED.length);
  const oneLane = pool.run.replace(/\n'\nlaunch \S+ bash -ec '\n/g, "\n");
  assert.ok(problems(oneLane).includes("the longest checks share a lane"));
  const [first, then] = ORDERED[0];
  assert.deepEqual(problems(pool.run.replace(`${first}\n${then}`, `${then}\n${first}`)), [`out of order: ${first}`]);
});

test("what changes a tracked file or the Rust toolchain finishes before the lanes start", () => {
  assert.equal(steps[at("CI contracts")].run, CONTRACTS, "shepherd.test.cjs rewrites .github/land/flaky.json while it runs");
  const rust = steps[at("Install Rust before the repository checks build with it in parallel")];
  assert.deepEqual(rust.run.split("\n"), ["scripts/ci/rustup.sh toolchain install --profile minimal", "scripts/ci/rustup.sh target add x86_64-unknown-linux-musl"]);
  for (const step of [steps[at("CI contracts")], rust]) {
    assert.equal(step.if, undefined);
    assert.ok(steps.indexOf(step) < steps.indexOf(pool), step.name);
  }
});

test("the root, Rust and Windows inputs still choose their own steps", () => {
  assert.equal(steps[at("Root script tests")].if, "inputs.root == 'true'");
  assert.equal(steps[at("Root script tests")].run, "pnpm run test:root");
  assert.equal(steps[at("Check Rust formatting")].if, "inputs.rust == 'true'");
  assert.equal(steps[at("Workspace tests including sync vectors")].if, "inputs.rust == 'true'");
  assert.equal(steps[at("Windows engine input checks")].if, "inputs.windows == 'true'");
});

function runLanes(t, bodies, cpus) {
  const dir = mkdtempSync(join(tmpdir(), "checks-action-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bin = join(dir, "bin");
  mkdirSync(bin);
  writeFileSync(join(bin, "nproc"), `#!/bin/sh\necho ${cpus}\n`);
  chmodSync(join(bin, "nproc"), 0o755);
  const start = pool.run.indexOf("launch update-verifiers");
  const end = pool.run.indexOf('for pid in "${pids[@]}"');
  assert.ok(start > 0 && end > start);
  const stubs = Object.entries(bodies).map(([name, body]) => `launch ${name} bash -ec '\n${body}\n'\n`).join("");
  const script = join(dir, "step.sh");
  writeFileSync(script, pool.run.slice(0, start) + stubs + pool.run.slice(end));
  const summary = join(dir, "summary.md");
  const result = spawnSync("bash", ["--noprofile", "--norc", "-eo", "pipefail", script], {
    encoding: "utf8",
    timeout: STUCK,
    env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, RUNNER_TEMP: dir, GITHUB_STEP_SUMMARY: summary },
  });
  const read = (path) => (existsSync(path) ? readFileSync(path, "utf8") : "");
  return { ...result, summary: read(summary), events: read(join(dir, "events")).trim().split("\n") };
}

test("lanes run at the same time, but never more than the runner has processors", (t) => {
  const meet = (own, other) => `echo start >>"$RUNNER_TEMP/events"\ntouch "$RUNNER_TEMP/${own}"\nuntil [ -f "$RUNNER_TEMP/${other}" ]; do [ -d "$RUNNER_TEMP" ] || exit 1; sleep 0.05; done\necho end >>"$RUNNER_TEMP/events"`;
  const { status, stdout, stderr, summary, events } = runLanes(t, { a: meet("a", "b"), b: meet("b", "a"), c: meet("c", "d"), d: meet("d", "c") }, 2);
  assert.equal(status, 0, stdout + stderr);
  let running = 0;
  const most = Math.max(...events.map((event) => (running += event === "start" ? 1 : -1)));
  assert.equal(most, 2);
  assert.match(summary, /^\| Check \| Seconds \| Exit \|\n\| --- \| --- \| --- \|\n(?:\| [abcd] \| \d+ \| 0 \|\n){4}\n$/);
});

test("a failed lane shows its whole log and fails the step, while the others still finish", (t) => {
  const { status, stdout, summary } = runLanes(t, { bad: "echo first line\nfalse\necho not reached", good: "echo quiet" }, 4);
  assert.equal(status, 1);
  assert.match(stdout, /::group::FAIL bad \(exit 1, \d+s\)\nfirst line\n::endgroup::\nok {4}\d+s {2}good\n/);
  assert.doesNotMatch(stdout, /not reached|quiet/);
  assert.match(summary, /\| bad \| \d+ \| 1 \|\n\| good \| \d+ \| 0 \|/);
});

test("a lane that ends without a status fails the step", (t) => {
  const { status, stdout, summary } = runLanes(t, { lost: "echo last words\nkill -9 $PPID", good: "true" }, 4);
  assert.equal(status, 1);
  assert.match(stdout, /::group::FAIL lost reported no status\nlast words\n::endgroup::/);
  assert.match(summary, /\| lost \| - \| missing \|/);
});
