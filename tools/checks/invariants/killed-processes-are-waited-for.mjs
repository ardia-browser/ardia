import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";

const ASSERTIONS = `
import ast, json, sys

def name(call):
    return getattr(call.func, "attr", getattr(call.func, "id", ""))

def looks_once(source):
    return [node.lineno for node in ast.walk(ast.parse(source))
            if isinstance(node, ast.Assert) or isinstance(node, ast.Call) and name(node).startswith("assert")
            if any(isinstance(part, ast.Call) and name(part) == "process_table" for part in ast.walk(node))]

json.dump([looks_once(source) for source in json.load(sys.stdin)], sys.stdout)
`;
const looksOnce = (sources) => JSON.parse(execFileSync("python3", ["-I", "-c", ASSERTIONS], { input: JSON.stringify(sources), encoding: "utf8" }));

test("no Python test looks once in the process table for a process it had killed, which can still be exiting", () => {
  assert.deepEqual(looksOnce([
    "self.assertNotIn(child, {pid for pid, _, _ in gpui.process_table()})",
    "self.assertNotIn(\n    child,\n    {pid for pid, _, _ in gpui.process_table()},\n    'left ) running',\n)",
    "assert child not in dict(process_table())",
    "assert (\n    child\n    not in dict(process_table())\n)",
    'for pid, parent, _ in gpui.process_table():\n    print(pid)\nself.assertEqual(alive.read(), b"")',
    'self.assertEqual(\n    alive.read(),\n    b"process_table()",\n)\nrows = gpui.process_table()',
  ]), [[1], [1], [1], [1], [], []]);
  const tests = execFileSync("git", ["ls-files", "*.test.py", "**/test_*.py"], { cwd: root, encoding: "utf8" }).split("\n").filter(Boolean);
  assert.ok(tests.includes("scripts/ci/test-runner.test.py"));
  const users = tests.filter((path) => read(path).includes("process_table"));
  const found = looksOnce(users.map(read)).flatMap((lines, index) => lines.map((line) => `${users[index]}:${line}`));
  assert.deepEqual(found, [], "give the process a pipe and read it to its end, as WindowsArchiveTest.lifeline does");
});

const waitsItself = {
  "scripts/platform/linux/launch-work.test.mjs": "countLaunch stops the process family and returns once it is gone",
  "scripts/platform/macos-engine-fallback.test.mjs": "macos.sh waits for the gh it started and then killed",
  "scripts/dev/agent/film-flow-visible.test.mjs": "endsWithin waits for its own child's exit, which is what the test checks",
  "scripts/perf/desktop/byte-ledger.test.mjs": "runSeries waits for its own child to close",
};
const nodeLooks = [
  /\bthrows\(\s*\(\)\s*=>\s*\{?\s*process\.kill\([^;]*?,\s*0\s*\)/g,
  /\b(?:const|let)\s+(\w+)\s*=\s*spawnSync\(\s*"ps",[^;]*\bstat=[^;]*;\s*assert\.\w+\([^;]*\b\1\b/g,
];
const nodeLooksOnce = (source) => nodeLooks.flatMap((look) => [...source.matchAll(look)]).map(({ index }) => source.slice(0, index).split("\n").length);

test("no Node test looks once for a process it had killed, unless the code under test waits for its exit (#20205)", () => {
  for (const once of [
    'assert.throws(() => process.kill(pid, 0), { code: "ESRCH" });',
    'assert.throws(\n  () => process.kill(Number(readFileSync(pid, "utf8")), 0),\n  { code: "ESRCH" },\n);',
    'const state = spawnSync("ps", ["-o", "stat=", "-p", pid], { encoding: "utf8" }).stdout.trim();\nassert.ok(!state || state.startsWith("Z"));',
  ]) assert.deepEqual(nodeLooksOnce(once), [1], once);
  for (const fine of [
    "assert.ok(await ended(pid));",
    "assert.doesNotThrow(() => process.kill(pid, 0));",
    'assert.throws(() => process.kill(pid, "SIGTERM"));\nassert.equal(left, 0);',
  ]) assert.deepEqual(nodeLooksOnce(fine), [], fine);
  const tests = execFileSync("git", ["ls-files", "*.test.mjs", "*.test.cjs"], { cwd: root, encoding: "utf8" }).split("\n").filter(Boolean);
  assert.ok(tests.includes("scripts/ci/checks-action.test.mjs"));
  const found = tests.flatMap((path) => nodeLooksOnce(read(path)).map((line) => ({ path, line })));
  assert.deepEqual(found.filter(({ path }) => !waitsItself[path]).map(({ path, line }) => `${path}:${line}`), [], "wait for it with ended() from scripts/lib/ended.mjs");
  assert.deepEqual(Object.keys(waitsItself).filter((path) => !found.some((look) => look.path === path)), [], "remove the exceptions that no longer look once");
});

const readsZombiesItself = {
  "scripts/platform/linux/smoke-webui.mjs": "drops zombies from a sandbox listing and asks about no process's end",
  "scripts/platform/linux/smoke.mjs": "runs in lab guests without scripts/lib/pid.mjs; its /proc rows count X, and macOS ps has no X",
  "scripts/lib/pid.test.mjs": "waits for a real zombie group leader",
  "tools/checks/invariants/killed-processes-are-waited-for.mjs": "holds the examples these checks refuse",
};
const zombieOnly = new RegExp([
  /\bstarts_?[wW]ith\(\s*[[(]?\s*b?["']Z["']\s*,?\s*[\])]/,
  /(?:[!=]==?|\s=|\b(?:eq|ne))\s*b?["']Z["']/,
  /\bin\s*[[({]\s*b?["']Z["']\s*,?\s*[\])}]/,
  /["']Z["']\s*(?:[!=]==?|\b(?:eq|ne)\b)/,
  /(?:[!=]=|\s=)\s*Z\b/,
  /(?:^|\bin|;;|\|)\s*["']?Z["']?\*?\)/,
  /\bmatches!\([^)]*["']Z["']\s*\)/,
  /\^\[?Z(?![Xx])|\\\) Z/,
].map(({ source }) => source).join("|"));
const zombieOnlyLines = (source) => source.split("\n").flatMap((line, index) => (zombieOnly.test(line) ? [index + 1] : []));

test("every check of a process state counts X and x as ended like Z, since a reaped process is briefly X (#19983, #21120)", () => {
  for (const wrong of [
    'return !/\\) Z/.test(stat);', 'return state !== "" && !state.startsWith("Z");', 'const up = fields[0] !== "Z";', "if ('Z' === state) return;", "until(() => !/^[^Z]/.test(state));",
    'rows if not state.startswith("Z")', 'rows if not state.startswith(("Z",))', 'if everything[pid][1] != "Z"', "return state not in ('Z',)",
    "state.starts_with('Z')", "state.starts_with(['Z'])", 'state == b"Z"', 'matches!(state, b"Z")',
    '[[ "$(ps -o stat= -p "$pid")" != Z* ]]', '[ "${stat%% *}" != Z ]', '[ "$state" = "Z" ]', "  Z*) return 1 ;;", 'case "$state" in Z*) exit ;; esac', '""|Z*) return 1 ;;',
    "awk '{ up = $3 !~ /^Z/ }'", "grep -q '^[Z]'", "perl -ne 'exit if $state eq \"Z\"'",
  ]) assert.deepEqual(zombieOnlyLines(wrong), [1], wrong);
  for (const fine of [
    "return !hasEnded(state);", 'assert.equal(hasEnded("Z"), true);', 'procStat(100, "Z", 100, 1)', 'stamp.endsWith("Z")', "return /^[ZXx]/.test(state);",
    'rows if not state.startswith(("Z", "X", "x"))', 'if everything[pid][1] not in ("Z", "X", "x")', "for state in 'ZXx':",
    "state.starts_with(['Z', 'X', 'x'])", '!matches!(state, b"Z" | b"X" | b"x")',
    '[[ "$(ps -o stat= -p "$pid")" != [ZXx]* ]]', '[[ "${stat%% *}" != [ZXx] ]]', "  Z*|X*|x*) return 1 ;;", "awk '{ up = $3 !~ /^[ZXx]/ }'",
  ]) assert.deepEqual(zombieOnlyLines(fine), [], fine);
  const listed = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).split("\n").filter(Boolean);
  const readers = listed("grep", "-lIE", "(^|[^A-Za-z_])stat=|/stat([^A-Za-z_]|$)", "--", ".", ":!third_party", ":!*/vendor/*", ":!*.md", ":!*.json", ":!*.patch");
  for (const path of ["crates/app/src/plugins/test_processes.rs", "plugins/cli/ts/src/browser-process.ts", "scripts/platform/linux/crash-report-test.sh", "scripts/platform/linux/interruptible.py", "scripts/dev/agent/deadline", "scripts/dev/agent/locked"])
    assert.ok(readers.includes(path), `${path} reads process states and has to be checked`);
  const paths = new Set([...readers, ...listed("ls-files", "scripts/**/*.mjs", "scripts/**/*.cjs")]);
  const found = [...paths].flatMap((path) => zombieOnlyLines(read(path)).map((line) => ({ path, line })));
  assert.deepEqual(found.filter(({ path }) => !readsZombiesItself[path]).map(({ path, line }) => `${path}:${line}`), [], "count Z, X and x as ended; Node scripts use hasEnded() or runningState() from scripts/lib/pid.mjs");
  assert.deepEqual(Object.keys(readsZombiesItself).filter((path) => !found.some((look) => look.path === path)), [], "remove the exceptions that no longer look for a zombie");
});

const escapeRe = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

const braceBlock = (source, open) => {
  let depth = 0;
  for (let i = open; i < source.length; i++) {
    if (source[i] === "{") depth++;
    else if (source[i] === "}" && --depth === 0) return source.slice(open, i + 1);
  }
  return source.slice(open);
};

const checkKillAwaits = (body, issue, issues) => {
  for (const match of body.matchAll(/\b([A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*)\.kill\s*\(/g)) {
    if (!new RegExp(`\\bawait\\s+${escapeRe(match[1])}\\.exited\\b`).test(body)) issues.push(issue);
  }
};

const unwaitedBunSpawn = (source) => {
  const issues = [];
  if (/["']tap\.ts["']/.test(source)) {
    for (const match of source.matchAll(/\bspawn\s*\(\s*\[[^\]]*"--listen"\s*,\s*([^,\]]+)/g)) {
      const value = match[1].trim();
      if (value !== '"0"' && value !== "'0'") {
        issues.push("fixed-tap-port");
        break;
      }
    }
  }
  if (/import\s*\{[^}]*\bspawn\b[^}]*\}\s*from\s*"bun"/.test(source)) {
    for (const match of source.matchAll(/cleanups\.push\(\s*(async\s*)?\([^)]*\)\s*=>\s*(\{|[^\n;)]+)/g)) {
      const isAsync = Boolean(match[1]);
      const body = match[2] === "{" ? braceBlock(source, match.index + match[0].length - 1) : match[2];
      if (/\.kill\s*\(/.test(body)) {
        if (!isAsync) issues.push("sync-cleanup-kill");
        checkKillAwaits(body, "unawaited-cleanup-kill", issues);
      }
    }
    for (const match of source.matchAll(/\b(?:afterEach|afterAll)\(\s*(async\s*)?\([^)]*\)\s*=>\s*(\{|[^\n;)]+)/g)) {
      const isAsync = Boolean(match[1]);
      const body = match[2] === "{" ? braceBlock(source, match.index + match[0].length - 1) : match[2];
      if (!isAsync && (/\.kill\s*\(/.test(body) || /\bcleanups\b/.test(body))) issues.push("sync-after-hook");
      if (/\bcleanups\b/.test(body) && !/\bawait\b/.test(body)) issues.push("unawaited-after-cleanups");
      checkKillAwaits(body, "unawaited-after-kill", issues);
    }
  }
  return [...new Set(issues)];
};

test("Bun-spawned CLI tests await subprocess exit and tap.ts tests bind an ephemeral port", () => {
  assert.deepEqual(
    unwaitedBunSpawn('import { spawn } from "bun";\nconst TAP = "tap.ts";\nspawn([x, TAP, "--listen", String(PORT)]);\ncleanups.push(() => { tap.kill(); });\nafterEach(() => { for (const c of cleanups) c(); });'),
    ["fixed-tap-port", "sync-cleanup-kill", "unawaited-cleanup-kill", "sync-after-hook", "unawaited-after-cleanups"],
  );
  assert.deepEqual(
    unwaitedBunSpawn('import { spawn } from "bun";\nconst TAP = "tap.ts";\nspawn([x, TAP, "--listen", "0"]);\ncleanups.push(async () => { if (tap.exitCode === null) tap.kill(); fs.rmSync(folder, { recursive: true, force: true }); });\nconst code = await tap.exited;\nafterEach(async () => { for (const c of cleanups.splice(0).reverse()) await c(); });'),
    ["unawaited-cleanup-kill"],
  );
  assert.deepEqual(
    unwaitedBunSpawn('import { spawn } from "bun";\nafterEach(async () => { for (const c of cleanups) c(); });'),
    ["unawaited-after-cleanups"],
  );
  assert.deepEqual(
    unwaitedBunSpawn('import { spawn } from "bun";\nconst code = await other.exited;\nafterEach(async () => { tap.kill(); });'),
    ["unawaited-after-kill"],
  );
  assert.deepEqual(
    unwaitedBunSpawn('import { spawn } from "bun";\nconst TAP = "tap.ts";\nspawn([x, TAP, "--listen", "0"]);\ncleanups.push(async () => { if (tap.exitCode === null) tap.kill(); await tap.exited; fs.rmSync(folder, { recursive: true, force: true }); });\nafterEach(async () => { for (const c of cleanups.splice(0).reverse()) await c(); });'),
    [],
  );
  const tests = execFileSync("git", ["ls-files", "plugins/cli/ts/tests/**/*.test.ts"], { cwd: root, encoding: "utf8" }).split("\n").filter(Boolean);
  assert.ok(tests.includes("plugins/cli/ts/tests/m3/tap.test.ts"));
  const found = tests.flatMap((path) => unwaitedBunSpawn(read(path)).map((issue) => `${path}:${issue}`));
  assert.deepEqual(found, [], "use --listen 0 for tap.ts and await .exited inside each async cleanup/afterEach hook");
});
