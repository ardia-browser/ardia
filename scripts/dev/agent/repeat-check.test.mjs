import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import "../../lib/scratch-git.mjs";
import { cargoTest, chanceByLuck, notTheSame, reader, shellQuoted, summary, verdict } from "./repeat-check.mjs";

const script = fileURLToPath(new URL("./repeat-check.mjs", import.meta.url));
const scratch = realpathSync(mkdtempSync(join(tmpdir(), "repeat-check-")));
test.after(() => rmSync(scratch, { recursive: true, force: true }));

const FLAKY = `import { mkdirSync } from "node:fs";
import { state } from "./state.mjs";
let run = 0;
for (;; run++) try { mkdirSync(process.env.RUNS + "/" + run); break; } catch {}
if (state === "racy" && run % 4 === 1) throw new RangeError("lost the race in run " + run);
if (state === "hangs" && run % 4 === 1) setInterval(() => {}, 1000);
`;

const read = (output, { command = [], failed = true } = {}) => {
  const { line, result } = reader(command);
  output.split("\n").forEach(line);
  return result(failed);
};

function checkout(before, after, files = {}) {
  const repo = mkdtempSync(join(scratch, "repo-"));
  const git = (...args) => execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.autocrlf=false", ...args], { encoding: "utf8" });
  const state = (value) => writeFileSync(join(repo, "state.mjs"), `export const state = "${value}";\n`);
  git("init", "-q");
  git("config", "core.autocrlf", "false");
  for (const [name, text] of Object.entries({ "flaky.mjs": FLAKY, ...files })) writeFileSync(join(repo, name), text);
  mkdirSync(join(repo, "kept"));
  cpSync(script, join(repo, "kept", "check.mjs"));
  state(before);
  git("add", ".");
  git("commit", "-qm", "before");
  if (after) {
    state(after);
    const patch = execFileSync("git", ["-C", repo, "diff", "-R", "--binary", "--full-index"]);
    writeFileSync(join(repo, "kept", "patch"), patch);
    git("add", ".");
    git("commit", "-qm", "after");
  }
  return repo;
}

function check(repo, [runs, atOnce, busy], command, env = {}) {
  const folder = join(mkdtempSync(join(scratch, "tmp-")), "linked with spaces");
  const real = mkdtempSync(join(scratch, "real-"));
  symlinkSync(real, folder, "junction");
  const seen = join(folder, "runs");
  mkdirSync(seen);
  const { NODE_TEST_CONTEXT: _, ...inherited } = process.env;
  const { status, stdout, stderr } = spawnSync(process.execPath, ["kept/check.mjs", "kept", String(runs), String(atOnce), String(busy), ...command], {
    cwd: repo,
    encoding: "utf8",
    timeout: 120_000,
    env: { ...inherited, TMPDIR: folder, TMP: folder, TEMP: folder, RUNS: seen, ...env },
  });
  assert.deepEqual(readdirSync(folder).filter((name) => name.startsWith("agent-repeat")), [], "nothing is left in the temp folder");
  return { status, said: stdout + stderr, tried: readdirSync(seen).length };
}

test("a race is counted on both sides, with its messages grouped, and proven when only the old code loses it", () => {
  const { status, said, tried } = check(checkout("racy", "fixed"), [20, 4, 1], ["node", "flaky.mjs"]);
  assert.equal(status, 0, said);
  assert.match(said, /repeat before: Without the change\nrepeat before: .* CPUs, 4 at once beside 1 busy loops\n/);
  assert.match(said, /repeat before: 5 of 20 runs failed\nrepeat before: {3}5x RangeError: lost the race in run \d+\nrepeat before: a run took [\d.]+ s \(middle\), [\d.]+ s \(slowest\)\n/);
  assert.match(said, /repeat after: 0 of 20 runs failed\n/);
  assert.match(said, /repeat after: PROVEN: 5 of 20 runs failed without the change, 0 of 20 with it/);
  assert.equal(tried, 40);
  assert.equal(said.split("the first run that failed ended with").length, 2, "only one failing run's output is shown for a side");
});

test("a change that doesn't end the failures, or a test that never failed, proves nothing", () => {
  assert.match(check(checkout("racy", "racy2"), [8, 2, 0], ["node", "-e", "process.exit(3)"]).said, /repeat after: 8 of 8 runs failed\nrepeat after: {3}8x exit 3\n[\s\S]*NOT PROVEN: it still fails with the change: 8 of 8/);
  const calm = check(checkout("fine", "fixed"), [6, 2, 0], ["node", "flaky.mjs"]);
  assert.equal(calm.status, 1);
  assert.match(calm.said, /NOT PROVEN: it never failed without the change in 6 runs\. Try more runs/);
});

test("a run that hangs is stopped, counted and named", () => {
  const { status, said } = check(checkout("hangs"), [4, 4, 0], ["node", "flaky.mjs"], { AGENT_TEST_SECONDS: "3" });
  assert.equal(status, 1, said);
  assert.match(said, /repeat now: 1 of 4 runs failed\nrepeat now: {3}1x ran out of time \(\d+ s\)\n/);
});

test("a side that runs out of time says how many runs it did", () => {
  const { said } = check(checkout("fine"), [400, 2, 0], ["node", "-e", "setTimeout(() => {}, 300)"], { AGENT_REPEAT_SECONDS: "2" });
  assert.match(said, /repeat now: time ran out after \d+ of 400 runs/);
});

test("arguments with spaces, quotes and dollars arrive unchanged", () => {
  const args = ["two words", "it's $HOME", 'say "hi"', "*"];
  const { status, said } = check(checkout("fine", undefined, { "args.mjs": `if (JSON.stringify(process.argv.slice(2)) !== ${JSON.stringify(JSON.stringify(args))}) throw new Error(JSON.stringify(process.argv))` }), [2, 1, 0], ["node", "args.mjs", ...args]);
  assert.equal(status, 0, said);
  assert.equal(shellQuoted(["it's"]), `'it'\\''s'`);
});

test("a command that can't start or runs no test proves nothing", () => {
  const missing = check(checkout("racy", "fixed"), [5, 2, 0], ["no-such-program-here"]);
  assert.equal(missing.status, 1);
  assert.match(missing.said, /NOT PROVEN: with the change, run 1 couldn't start: /);
  const none = check(checkout("fine", undefined, { "a.test.mjs": 'import test from "node:test"; test("one", () => {});' }), [5, 2, 0], ["node", "--test", "--test-name-pattern=nothing-like-it", "a.test.mjs"]);
  assert.equal(none.status, 1, none.said);
  assert.match(none.said, /NOT PROVEN: this code, the command ran no test/);
  assert.equal(check(checkout("fine", undefined, { "a.test.mjs": 'import test from "node:test"; test("one", () => {});' }), [2, 2, 0], ["node", "--test", "--test-name-pattern=one", "a.test.mjs"]).status, 0);
  for (const output of ["running 0 tests\n\ntest result: ok. 0 passed", "Ran 0 tests in 0.000s\n\nOK", "running 1 test\ntest race ... ignored\n", "running 1 test\ntest race ... ignored, too slow\n", "﹣ race (0.1ms) # SKIP\nℹ tests 1\n", "test_a (m.C.test_a) ... skipped 'no'\nRan 1 test in 0.0s\n"]) assert.ok(read(output).none, output);
  for (const output of ["running 0 tests\n\nrunning 3 tests\ntest a ... ok\n", "ran 10 tests, running 0 tests later", "running 2 tests\ntest a ... ignored\ntest b ... ok\n"]) assert.ok(!read(output).none, output);
});

test("the Cargo repeat runner lets each test show its first window", () => {
  const folder = mkdtempSync(join(scratch, "window-"));
  const plan = join(folder, "plan.json");
  const results = join(folder, "runs.jsonl");
  const command = ["cargo", "test", "--test", "attached_windows"];
  writeFileSync(plan, JSON.stringify({ command, results, runs: 2, atOnce: 1, busy: 0, budget: 60, limit: 30 }));
  const args = [script, "--each", plan];
  if (process.platform === "win32") {
    args.push("python", "-c", `
import ctypes as c
user = c.windll.user32
user.CreateWindowExW.restype = c.c_void_p
WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW, SW_SHOWDEFAULT = 0x08000000, 0x00CF0000, 10
hwnd = c.c_void_p(user.CreateWindowExW(WS_EX_NOACTIVATE, "STATIC", "", WS_OVERLAPPEDWINDOW, -32000, -32000, 1, 1, None, None, None, None))
if not hwnd:
    raise c.WinError()
try:
    user.ShowWindow(hwnd, SW_SHOWDEFAULT)
    if not user.IsWindowVisible(hwnd):
        raise RuntimeError("the first window stayed hidden")
finally:
    user.DestroyWindow(hwnd)
`);
  } else {
    const probe = join(folder, "probe.mjs");
    writeFileSync(probe, `
import { ChildProcess } from "node:child_process";
const { spawn } = ChildProcess.prototype;
ChildProcess.prototype.spawn = function(options) {
  if (options.windowsHide) throw new Error("the first window would stay hidden on Windows");
  return spawn.call(this, options);
};
`);
    args.unshift("--import", probe);
    args.push(process.execPath, "-e", "");
  }
  execFileSync(process.execPath, args);
  const runs = readFileSync(results, "utf8").trim().split("\n").map(JSON.parse);
  assert.deepEqual(runs.map(({ why }) => why), ["", ""]);
});

test("cargo test builds once for each side, and only its test programs repeat", { skip: process.platform === "win32" && "stands in for cargo with a bash script" }, () => {
  const bin = mkdtempSync(join(scratch, "bin-"));
  const calls = join(bin, "calls");
  const cargo = (builds) => {
    rmSync(calls, { force: true });
    writeFileSync(
      join(bin, "cargo"),
      `#!/bin/bash
if [ "$1" = -vV ]; then echo "host: x86_64-test-os.1"; exit 0; fi
[ "$1" = --config ] || exit 64
runner=$(node -e 'const [key, value] = process.argv[1].split(".runner="); if (key !== "target.\\u0027x86_64-test-os.1\\u0027") process.exit(1); for (const word of JSON.parse(value)) console.log(word)' "$2") || exit 65
IFS=$'\\n' read -r -d '' -a words <<< "$runner"
shift 2
echo "$*" >> "${calls}"
${builds ? "" : 'grep -q fixed state.mjs || { echo "error[E0425]"; exit 101; }'}
printf '#!/bin/bash\\necho "running 0 tests"\\n' > "${bin}/empty"
printf '#!/bin/bash\\necho "running 1 test"; echo "test race ... seen"; echo "$*" >> "${bin}/args"; exec node "%s/flaky.mjs"\\n' "$PWD" > "${bin}/real"
chmod +x "${bin}/empty" "${bin}/real"
"\${words[@]}" "${bin}/empty" --exact && "\${words[@]}" "${bin}/real" --exact
`,
    );
    chmodSync(join(bin, "cargo"), 0o755);
  };
  const env = { PATH: `${bin}${delimiter}${process.env.PATH}` };
  cargo(true);
  const built = check(checkout("racy", "fixed"), [20, 4, 0], ["cargo", "test", "-p", "demo", "--lib", "race", "--", "--exact"], env);
  assert.equal(built.status, 0, built.said);
  assert.match(built.said, /repeat after: PROVEN: 5 of 20/);
  assert.deepEqual(readFileSync(calls, "utf8").trim().split("\n"), Array(2).fill("test -p demo --lib race -- --exact"));
  assert.equal(readFileSync(join(bin, "args"), "utf8").trim().split("\n").length, 40);
  cargo(false);
  const broken = check(checkout("racy", "fixed"), [4, 2, 0], ["cargo", "test", "--lib"], env);
  assert.equal(broken.status, 1);
  assert.match(broken.said, /NOT PROVEN: without the change, cargo test didn't build or start it \(exit 101\)/);
  rmSync(calls);
  assert.match(check(checkout("fine"), [4, 2, 0], ["cargo", "test", "race"], env).said, /NOT PROVEN: this cargo test also runs doctests/);
  assert.ok(!existsSync(calls));
});

test("cargo test is found behind env, a path and a toolchain", () => {
  assert.deepEqual(cargoTest(["env", "A=b", "/x/cargo", "+nightly", "t", "--test=race", "--target", "a-b"]), { cargo: ["env", "A=b", "/x/cargo", "+nightly"], named: true, target: "a-b", rest: ["t", "--test=race", "--target", "a-b"] });
  for (const cargo of ["cargo.exe", "C:\\\\tools\\\\Cargo.EXE", "C:/tools/cargo.exe", "/usr/bin/cargo"]) assert.deepEqual(cargoTest([cargo, "test", "--lib"])?.cargo, [cargo]);
  assert.equal(cargoTest(["mycargo", "test", "--lib"]), null);
  assert.equal(cargoTest(["cargo", "test", "race", "--", "--lib"]).named, false);
  assert.equal(cargoTest(["cargo", "build"]), null);
  assert.equal(cargoTest(["bash", "-c", "cargo test"]), null);
});

test("the reason is the failing line of a Rust, Node or Python test, and otherwise the last line", () => {
  const reasons = [
    ["thread 'main' panicked at src/a.rs:3:9:\nthe fade shows its layer\nnote: run with", "the fade shows its layer"],
    ["✖ race (3ms)\n  AssertionError [ERR_ASSERTION]: 1 == 2\n      at x", "AssertionError [ERR_ASSERTION]: 1 == 2"],
    ['Traceback (most recent call last):\n  File "a.py", line 1\n    raise ValueError("x")\njson.decoder.JSONDecodeError: no value\r\n', "json.decoder.JSONDecodeError: no value"],
    ["\u001b[31mbuilding\u001b[0m\nport in use\n\n", "port in use"],
    ["", ""],
  ];
  for (const [output, expected] of reasons) assert.equal(read(output).why, expected);
});

test("a few failures before and none after are called luck until there are enough", () => {
  const side = (failed, runs) => ({ failed, runs });
  assert.equal(chanceByLuck(side(1, 50), side(0, 50)), 0.5);
  assert.equal(verdict(side(4, 100), side(0, 100)).proven, false);
  assert.match(verdict(side(4, 100), side(0, 100)).text, /too few failures without the change to tell.* 6\.1% of the time/);
  assert.equal(verdict(side(5, 100), side(0, 100)).proven, true);
  assert.equal(chanceByLuck(side(1, 2), side(0, 38)), 0.05);
  assert.equal(verdict(side(1, 2), side(0, 38)).proven, false, "exactly 5% is not below 5%");
  assert.equal(verdict(side(1, 2), side(0, 39)).proven, true);
  assert.equal(verdict(side(100, 100), side(1, 100)).proven, false);
  assert.match(verdict(side(173, 288), side(0, 288)).text, /less than 0\.1% of the time/);
});

test("a summary shows the five most common messages and how many more there were", () => {
  const results = "abcdefg".split("").flatMap((letter, i) => Array.from({ length: 8 - i }, (_, n) => ({ ms: 1000 * n, why: `${letter} broke at 0x${n}f after ${n}.5 ms` })));
  const { lines, failed, runs } = summary("Title", [...results, { ms: 20_000, why: "" }], 36);
  assert.deepEqual([failed, runs], [35, 36]);
  assert.deepEqual(lines.slice(1, 4), ["35 of 36 runs failed", "  8x a broke at 0x0f after 0.5 ms", "  7x b broke at 0x0f after 0.5 ms"]);
  assert.equal(lines.at(-2), "  and 2 other messages");
  assert.match(lines.at(-1), /, 20 s \(slowest\)$/);
});

test("a card takes only the finished result of its own run, never what a test printed", () => {
  const log = join(scratch, "ci.log");
  const cards = () => spawnSync(process.execPath, [script, "--cards", log, join(scratch, "77"), "Ab3dEf9h"], { encoding: "utf8" }).stdout;
  writeFileSync(log, "repeat before: printed by a test\nrepeat: results Zz\nrepeat after: 0 of 9 runs failed\nrepeat: end of results Zz\nrepeat: NOT PROVEN: with the change, run 1 ran no test\n");
  assert.equal(cards(), "run: the log holds no complete result, so there is no text for a card\n");
  writeFileSync(log, "repeat: results Ab3dEf9h\nrepeat before: Without the change\nrepeat after: With the change\n");
  assert.match(cards(), /no complete result/, "a log cut short has no end mark");
  assert.ok(!existsSync(join(scratch, "77.before.txt")));
  writeFileSync(log, "repeat before: printed by a test\nrepeat: results Ab3dEf9h\nrepeat before: Without the change\nrepeat before: \nrepeat before:   3x lost\nrepeat after: With the change\nrepeat after: PROVEN: x\nrepeat: end of results Ab3dEf9h\n");
  assert.equal(cards(), ["before", "after"].map((side) => `run: result as text in ${join(scratch, `77.${side}.txt`)}\n`).join(""));
  assert.equal(readFileSync(join(scratch, "77.before.txt"), "utf8"), "Without the change\n\n  3x lost\n");
  assert.equal(readFileSync(join(scratch, "77.after.txt"), "utf8"), "With the change\nPROVEN: x\n");
});

test("long messages that differ only in their numbers stay one group, shown cut short", () => {
  const results = [1.5, 22.75, 333.125].map((at) => ({ ms: 10, why: `${"x".repeat(140)} started at ${at}, ended at ${at + 1}` }));
  const { lines } = summary("Title", results, 3);
  assert.deepEqual(lines.slice(2, -1), [`  3x ${results[0].why.slice(0, 160)}…`]);
});

test("the very first run counts, so a failure in it is never lost", () => {
  const files = { "once.mjs": 'import { mkdirSync } from "node:fs"; try { mkdirSync(process.env.RUNS + "/0"); } catch { process.exit(0); } throw new Error("only the first");' };
  const { status, said } = check(checkout("fine", undefined, files), [5, 2, 0], ["node", "once.mjs"]);
  assert.equal(status, 1, said);
  assert.match(said, /repeat now: 1 of 5 runs failed\nrepeat now: {3}1x Error: only the first/);
});

test("code that doesn't load without the change is no failing test", () => {
  const imports = 'import { state } from "./state.mjs";\nimport test from "node:test";\ntest("fixed", () => { if (state !== "fixed") throw new Error("no"); });\n';
  const broken = checkout('fine"; const = "', "fixed", { "a.test.mjs": imports, "plain.mjs": 'import { state } from "./state.mjs"; if (state !== "fixed") throw new Error("no");' });
  const tested = check(broken, [6, 3, 0], ["node", "--test", "a.test.mjs"]);
  assert.equal(tested.status, 1, tested.said);
  assert.match(tested.said, /repeat before: 6 of 6 runs failed[\s\S]*NOT PROVEN: without the change this didn't run: fixed\. A failure to load/);
  const again = checkout('fine"; const = "', "fixed", { "plain.mjs": 'import { state } from "./state.mjs"; if (state !== "fixed") throw new Error("no");' });
  assert.match(check(again, [6, 3, 0], ["node", "plain.mjs"]).said, /NOT PROVEN: without the change the code doesn't load: SyntaxError/);
  const works = checkout("fine", "fixed", { "a.test.mjs": imports });
  assert.match(check(works, [6, 3, 0], ["node", "--test", "a.test.mjs"]).said, /PROVEN: 6 of 6 runs failed without the change, 0 of 6 with it/);
});

const id = (path, occurrence = 1, note = "", kind = "node") => JSON.stringify([kind, path, occurrence, note]);
const identities = (names, kind = "node") => names?.map((name) => id([name], 1, "", kind));

test("only the same tests from one test program are compared", () => {
  const lib = "/t/deps/demo-0123456789abcdef";
  const ran = (program, tests, why = "") => [{ ms: 1, why: "stopped by SIGABRT", ended: false, program }, { ms: 1, why, tests: identities(tests), ended: true, program }, { ms: 1, why, same: true, ended: true, program }];
  const run = (more) => ({ ms: 1, why: "", ended: true, program: lib, ...more, tests: identities(more.tests) });
  assert.equal(notTheSame(ran(lib, ["race"]), ran("/u/demo-fedcba9876543210", ["race"])), "");
  assert.match(notTheSame(ran(lib, ["calm", "race"]), ran(lib, ["calm"])), /^with the change this didn't run: race$/);
  assert.match(notTheSame(ran(lib, ["calm"]), ran(lib, ["calm", "race"])), /^without the change this didn't run: race\./);
  assert.match(notTheSame(ran(lib, ["race"]), [...ran(lib, ["race"]), ...ran("/t/other-0123456789abcdef", ["race"])]), /^more than one test program ran \(demo, other\)/);
  assert.match(notTheSame([run({ ended: false, why: "ran out of time (120 s)" })], ran(lib, ["race"])), /^without the change it never ran to its end/);
  assert.equal(notTheSame(ran(lib, ["race"], "SyntaxError: Unexpected token in JSON"), ran(lib, ["race"])), "", "a named test may fail while it parses something");
  const many = Array.from({ length: 50_000 }, (_, i) => `test_${i}`);
  assert.equal(notTheSame(ran(lib, many), ran(lib, many)), "");
  assert.match(notTheSame(ran(lib, ["race"]), [run({}), run({ tests: ["race"] })]), /^its output doesn't name the tests that ran/);
  assert.match(notTheSame(ran(lib, ["race"]), [...ran(lib, ["race"]), run({ tests: ["calm"] })]), /^with the change, not every run had the same tests: race$/);
  assert.match(notTheSame([...ran(lib, ["calm", "race"], "x"), run({ tests: ["calm"] })], ran(lib, ["calm", "race"])), /^without the change, not every run had the same tests: race$/);
  assert.equal(notTheSame([...ran(lib, ["calm", "race"], "x"), run({ tests: ["calm"], why: "exit 1" })], ran(lib, ["calm", "race"])), "", "a failure may end a run early");
});

test("the tests that ran are read from Rust, Node and Python output, and skipped ones aren't among them", () => {
  const tests = (output, command) => read(output, { command }).tests;
  assert.deepEqual(tests("running 4 tests\ntest a::two ... FAILED\ntest a::one ... ok\ntest b - should panic ... ok\ntest c ... ignored\n"), identities(["a::one", "a::two", "b"], "rust"));
  assert.deepEqual(tests("✖ race: it's late (3.5ms)\n✔ inner (1ms)\n﹣ later (1ms) # SKIP\nℹ tests 3\nℹ suites 0\n✖ failing tests:\n✖ race: it's late (3.5ms)\n"), identities(["inner", "race: it's late"]));
  assert.deepEqual(tests("▶ a\n  ✖ race (1ms)\n  ▶ deep\n    ✔ race (1ms)\n  ✔ deep (1ms)\n✖ a (2ms)\n▶ b\n  ✔ race (1ms)\n✔ b (1ms)\n✔ race (1ms)\n✔ race (1ms)\nℹ tests 5\nℹ suites 3\n✖ failing tests:\n✖ race (1ms)\n"), [id(["a", "deep", "race"]), id(["a", "deep"]), id(["a", "race"]), id(["a"]), id(["b", "race"]), id(["b"]), id(["race"]), id(["race"], 2)]);
  assert.deepEqual(tests("test_a (m.C.test_a) ... ok\r\ntest_b (m.C.test_b)\r\nSays more ... FAIL\r\ntest_c (m.C.test_c) ... skipped 'no'\r\nRan 3 tests in 0.1s\r\n"), identities(["test_a (m.C.test_a)", "test_b (m.C.test_b)"], "unittest"));
  assert.deepEqual(tests("a.py::test_a PASSED [ 50%]\na.py::test_b SKIPPED [100%]\n=== 1 passed, 1 skipped in 0.01s ===\n"), identities(["a.py::test_a"], "pytest"));
  assert.deepEqual(tests("a b.py::test_a[hello world] PASSED [ 33%]\na b.py::test_a[it PASSED twice] FAILED [ 66%]\na b.py::test_c SKIPPED (not now) [100%]\nFAILED a b.py::test_a[it PASSED twice] - assert 0\n"), identities(["a b.py::test_a[hello world]", "a b.py::test_a[it PASSED twice]"], "pytest"));
  assert.deepEqual(tests("test_a (m.C.test_a) ... ok\n✔ log\ntest_b (m.C.test_b) ... FAIL\n"), identities(["test_a (m.C.test_a)", "test_b (m.C.test_b)"], "unittest"));
  assert.deepEqual(tests("running 1 test\ntest race ... ok\n", ["cargo", "test", "--test", "node"]), identities(["race"], "rust"));
  assert.deepEqual(tests("anything else\n"), ["the command itself"]);
  for (const output of ["running 1 test\n.\ntest result: ok. 1 passed\n", "F\nRan 1 test in 0.0s\n", "TAP version 13\nok 1 - race\n", "=== 1 passed in 0.01s ==="]) assert.equal(tests(output), null, output);
  for (const command of [["node", "--test", "--test-reporter=dot", "a.mjs"], ["env", "-S", "node --test --test-reporter=dot a.mjs"], ["bash", "-c", "'/x/node' --test --test-reporter=dot a.mjs"]]) assert.equal(tests(".\n", command), null, command.join(" "));
  assert.equal(tests('<?xml version="1.0" encoding="utf-8"?>\n<testsuites>\n\t<testcase name="race" time="0.001" classname="test"/>\n</testsuites>\n', ["npm", "test"]), null);
});

test("Swift Testing results compare as whole commands despite sharing Node's check mark", () => {
  const run = (output) => ({ ended: true, program: "swift", ...read(output, { command: ["swift", "test"] }) });
  const before = run("✘ Test race() failed after 0.001 seconds with 1 issue.");
  const after = run("✔ Test race() passed after 0.002 seconds.\n✔ Suite Cases passed after 0.002 seconds.\n✔ Test run with 1 test in 1 suite passed after 0.002 seconds.");
  assert.deepEqual(after.tests, ["the command itself"]);
  assert.equal(notTheSame([before], [after]), "");
  const name = "Test race() passed after 0.002 seconds.";
  assert.deepEqual(read(`✔ ${name} (1ms)\nℹ tests 1\nℹ suites 0`).tests, identities([name]));
});

test("Node paths and occurrence numbers stay distinct with LF and CRLF output", () => {
  const names = ["race", "race (2)", "a > race", "a\nb", "a\nc", "a (1ms)", "a\r\nb", "a\r", "a\u001b[31mb"];
  for (const suite of names) for (const leaf of names) {
    for (const first of [true, false]) {
      const rows = first ? ["﹣", "✔"] : ["✔", "﹣"];
      const output = [`▶ ${suite}`, ...rows.map((mark) => `  ${mark} ${leaf} (1ms)`), `✔ ${suite} (2ms)`, "ℹ tests 2", "ℹ suites 1"];
      const expected = [id([suite, leaf], first ? 2 : 1), id([suite])].sort();
      const log = output.join("\n") + "\n";
      assert.deepEqual(read(log).tests, expected);
      assert.deepEqual(read(log.replaceAll("\n", "\r\n")).tests, expected);
    }
  }
});

test("Node annotations distinguish executed tests without changing their occurrence numbers", () => {
  const output = "✔ race (1ms) # TODO\n⚠ race (1ms) # TODO\n﹣ race (1ms) # reason\n✔ race (1ms) # SKIP\n✔ race (1ms)\nℹ tests 5\nℹ suites 0";
  assert.deepEqual(read(output).tests, [id(["race"], 1, " # TODO"), id(["race"], 2, " # TODO"), id(["race"], 4, " # SKIP"), id(["race"], 5)]);
});

test("a duration in a Node annotation or suite name isn't taken for the row's own", () => {
  const notes = ["takes (100ms)", "(100ms)"];
  for (const note of notes) for (const end of ["\n", "\r\n"]) {
    const tests = (ms, output) => read(output.replaceAll("MS", `(${ms}ms)`).replaceAll("\n", end)).tests;
    for (const ms of [0.5, 12.25]) {
      assert.deepEqual(tests(ms, `✔ race MS # ${note}\nℹ tests 1\nℹ suites 0\nℹ todo 1\n`), [id(["race"], 1, ` # ${note}`)]);
      for (const suite of ["suite", "suite (1ms) # b", "suite (1ms) # b\nc", "suite\nc (1ms) # b"]) {
        assert.deepEqual(tests(ms, `▶ ${suite}\n  ✔ race MS\n✔ ${suite} MS # ${note}\nℹ tests 1\nℹ suites 1\n`), [id([suite, "race"]), id([suite], 1, ` # ${note}`)].sort(), suite);
      }
    }
  }
  assert.equal(read("▶ a (1ms) # b\n  ✔ race (1ms)\n✔ a (2ms)\nℹ tests 1\nℹ suites 1").tests, null);
});

test("wrapped Node runs require complete names, matching suites and totals", () => {
  const tests = (output) => read(output, { command: ["npm", "test"] }).tests;
  for (const output of [
    "▶ a", "✔ race", "✔ race (1ms)", "✔ race (1ms)\nℹ tests 1",
    "✔ race (1ms)\nℹ tests 2\nℹ suites 0",
    "✔ race (1ms)\ntiming (2ms)\nℹ tests 1\nℹ suites 0",
    "▶ a\nb\n  ✔ race (1ms)\n✔ a\nc (2ms)\nℹ tests 1\nℹ suites 1",
    "▶ a\n  ✔ race (1ms)\nℹ tests 1\nℹ suites 0",
    `✔ ${"界".repeat(70000)} (1ms)\nℹ tests 1\nℹ suites 0`,
    "✔ empty (1ms)\nℹ tests 0\nℹ suites 1",
  ]) assert.equal(tests(output), null, output);
  assert.deepEqual(tests("running 1 test\n✔ race (1ms)\nℹ tests 1\nℹ suites 0\nℹ start of coverage report\nℹ end of coverage report"), identities(["race"]));
});

test("each Node report of one wrapper is checked by itself, and their tests are compared together", () => {
  const report = (name, mark = "✔") => `${mark} ${name} (1ms)\nℹ tests 1\nℹ suites 0\nℹ pass 1\n`;
  const broken = `${report("race", "✖")}\n✖ failing tests:\n\ntest at a.test.mjs:1:1\n✖ race (1ms)\n  Error: lost\n  ✔ fake (1ms)\n\ntest at a.test.mjs:2:1\n✖ again (1ms)\n  Error: lost\n`;
  const inSuite = "▶ a\n  ✔ race (1ms)\n✔ a (2ms)\nℹ tests 1\nℹ suites 1\n";
  const tests = (output) => read(output, { command: ["npm", "test"] }).tests;
  assert.deepEqual(tests(report("control") + report("race")), identities(["control", "race"]));
  assert.deepEqual(tests(report("race") + report("race")), [id(["race"]), id(["race"], 2)]);
  assert.deepEqual(tests(report("control") + inSuite), [id(["a", "race"]), id(["a"]), id(["control"])].sort());
  assert.deepEqual(tests(report("control") + broken), identities(["control", "race"]));
  assert.deepEqual(tests(broken + report("control")), identities(["control", "race"]), "a repeated failure is no new report");
  assert.deepEqual(tests(`${report("control")}✔ built\n`), identities(["control"]));
  for (const output of [
    `${report("control")}✔ race (1ms)\n`,
    `${report("control")}ℹ tests 1\nℹ suites 0\n`,
    `${report("control")}✔ race (1ms)\nℹ tests 2\nℹ suites 0\n`,
    `✔ control (1ms)\nℹ tests 2\nℹ suites 0\n✔ race (1ms)\n✔ calm (1ms)\nℹ tests 1\nℹ suites 0\n`,
    `✔ control (1ms)\nℹ tests 1\n${report("race")}`,
    `${report("control")}▶ a\n  ✔ race (1ms)\nℹ tests 1\nℹ suites 0\n`,
  ]) assert.equal(tests(output), null, output);
  const run = (output) => ({ ended: true, program: "bash", ...read(output) });
  const parent = "▶ b\n  ✔ c (1ms)\n✔ b (2ms)\nℹ tests 2\nℹ suites 0\n";
  const empty = "✔ b (1ms)\n✔ c (1ms)\nℹ tests 1\nℹ suites 1\n";
  assert.match(notTheSame([run(parent + empty)], [run(parent + empty)]), /an empty suite/, "one report can't hide another's empty suite");
  assert.equal(notTheSame([run(inSuite + report("control"))], [run(report("control") + inSuite)]), "", "report order must not change suite count comparison");
});

test("a complete Node report counts after another framework's names, and a lone check mark doesn't", () => {
  const python = "test_a (m.C.test_a) ... ok\nRan 1 test in 0.1s\n\nOK\n";
  const name = "test_a (m.C.test_a)";
  const tests = (output) => read(output).tests;
  assert.deepEqual(tests(`${python}✔ race (1ms)\nℹ tests 1\nℹ suites 0\n`), [id(["race"]), id([name], 1, "", "unittest")].sort());
  assert.deepEqual(tests(`${python}▶ a\n  ✖ race (1ms)\n✖ a (2ms)\nℹ tests 1\nℹ suites 1\n✖ failing tests:\n✖ race (1ms)\n`), [id(["a", "race"]), id(["a"]), id([name], 1, "", "unittest")].sort());
  for (const mark of ["✔ log", "▶ log", "✔ log\n✔ more"]) assert.deepEqual(tests(`${python}${mark}\ntest_b (m.C.test_b) ... FAIL\n`), identities([name, "test_b (m.C.test_b)"], "unittest"), mark);
  assert.deepEqual(tests(`${python}✔ log\n${"more\n".repeat(20_000)}test_b (m.C.test_b) ... FAIL\n`), identities([name, "test_b (m.C.test_b)"], "unittest"), "a long log");
  assert.deepEqual(tests("✔ prepared\ntest_a (m.C.test_a) ... ok\nRan 1 test in 0.1s\n"), identities([name], "unittest"), "a stray status line before the first Python result");
  assert.equal(tests(`${python}✔ race (1ms)\nℹ tests 2\nℹ suites 0\n`), null, "an incomplete report");
  for (const cut of ["✔ race (1ms)", "▶ a\n  ✔ race (1ms)", "✔ built\n✔ race (1ms)", "✔ race\nlost (1ms)"]) for (const output of [`${python}${cut}\n`, `${cut}\n${python}`]) assert.equal(tests(output), null, output);
});

test("an empty Node report hides no test of another framework, and alone it ran nothing", () => {
  const none = "ℹ tests 0\nℹ suites 0\n";
  const python = "test_race (m.C.test_race) ... FAIL\nRan 1 test in 0.1s\n";
  const name = "test_race (m.C.test_race)";
  for (const [output, expected] of [[none + python, identities([name], "unittest")], [python + none, identities([name], "unittest")], [`${none}✔ race (1ms)\nℹ tests 1\nℹ suites 0\n`, identities(["race"])]]) {
    const { none: empty, tests } = read(output);
    assert.deepEqual([empty, tests], [false, expected], output);
  }
  for (const output of [none, none + none, `${none}test_race (m.C.test_race) ... skipped 'no'\nRan 1 test in 0.1s\n`, `${none}Ran 0 tests in 0.0s\n`]) assert.equal(read(output).none, true, output);
});

test("tests another framework names after Node's stay in the comparison", () => {
  const run = (output) => ({ ended: true, program: "bash", ...read(`✔ control (1ms)\nℹ tests 1\nℹ suites 0\n${output}`, { command: ["npm", "test"] }) });
  for (const [kind, name, ran, skipped] of [
    ["unittest", "test_race (m.C.test_race)", "test_race (m.C.test_race) ... FAIL", "test_race (m.C.test_race) ... skipped 'no'"],
    ["pytest", "a.py::test_race", "a.py::test_race FAILED [100%]", "a.py::test_race SKIPPED [100%]"],
    ["rust", "race", "test race ... FAILED", "test race ... ignored"],
  ]) {
    assert.deepEqual(run(ran).tests, [id(["control"]), id([name], 1, "", kind)].sort());
    assert.equal(notTheSame([run(ran)], [run(ran)]), "");
    assert.equal(notTheSame([run(ran)], [run(skipped)]), `with the change this didn't run: ${name} [${kind}]`);
  }
  const other = (output) => ({ ended: true, program: "bash", ...read(output) });
  assert.match(notTheSame([run("test race ... FAILED")], [other("✔ control (1ms)\n✔ race (1ms)\nℹ tests 2\nℹ suites 0")]), /without the change this didn't run: race \[node\]/, "a Node test can't stand in for a Rust one");
  const named = "✖ a::b PASSED (1ms)";
  assert.deepEqual(read(`${named}\nℹ tests 1\nℹ suites 0\n✖ failing tests:\n${named}`).tests, [id(["a::b PASSED"])]);
});

test("tests from different frameworks never collide in either execution order", () => {
  const run = (output) => ({ ended: true, program: "bash", ...read(output) });
  const rustFirst = run("running 1 test\ntest race ... FAILED\n✔ control (1ms)\nℹ tests 1\nℹ suites 0\n");
  const nodeSameName = run("✔ control (1ms)\n✔ race (1ms)\nℹ tests 2\nℹ suites 0\n");
  assert.match(notTheSame([rustFirst], [nodeSameName]), /without the change this didn't run: race \[node\]/);
  const nodeFirst = run("✔ control (1ms)\nℹ tests 1\nℹ suites 0\nrunning 1 test\ntest race ... FAILED\n");
  assert.match(notTheSame([nodeFirst], [nodeSameName]), /without the change this didn't run: race \[node\]/);
  const pyFirst = run("test_race (m.C.test_race) ... FAIL\nRan 1 test in 0.1s\n✔ control (1ms)\nℹ tests 1\nℹ suites 0\n");
  const nodeWithPyName = run("✔ control (1ms)\n✔ test_race (m.C.test_race) (1ms)\nℹ tests 2\nℹ suites 0\n");
  assert.match(notTheSame([pyFirst], [nodeWithPyName]), /without the change this didn't run: test_race \(m\.C\.test_race\) \[node\]/);
});

test("a Node duration is taken only when the row leaves one reading", () => {
  const colored = "\u001b[32m✔ race (100ms) # detail \u001b[90m(0.3ms)\u001b[39m # takes (200ms)\u001b[39m\n\u001b[34mℹ tests 1\u001b[39m\n\u001b[34mℹ suites 0\u001b[39m\n\u001b[34mℹ todo 1\u001b[39m\n";
  assert.deepEqual(read(colored).tests, [id(["race (100ms) # detail"], 1, " # takes (200ms)")]);
  const report = (rows, todo) => read(`${rows.join("\n")}\nℹ tests ${rows.length}\nℹ suites 0\nℹ todo ${todo}\n`);
  assert.deepEqual(report(["✔ race (100ms) # detail (0.3ms)"], 0).tests, [id(["race (100ms) # detail"])]);
  assert.deepEqual(report(["✔ race (100ms) # detail (0.3ms) # EXPECTED FAILURE"], 0).tests, [id(["race (100ms) # detail"], 1, " # EXPECTED FAILURE")]);
  assert.deepEqual(report(["⚠ race (0.3ms) # takes (100ms)", "✔ calm (1ms)"], 1).tests, [id(["calm"]), id(["race"], 1, " # takes (100ms)")]);
  for (const rows of [
    ["✔ race (100ms) # detail (0.944909ms)", "✔ other (0.144789ms) # takes (200ms)"],
    ["✔ race (0.3ms) # takes (100ms) # TODO"],
    ["⚠ race (100ms) # detail (0.3ms) # TODO"],
  ]) {
    const { tests, problem } = report(rows, 1);
    assert.equal(tests, null, rows[0]);
    assert.ok(problem.includes(rows[0]), problem);
  }
});

test("a line that may belong to a Node test's name stops the comparison and is named", () => {
  const run = (output) => ({ ended: true, program: "node", ...read(output) });
  const totals = (count) => `\nℹ tests ${count}\nℹ suites 0\nℹ todo 0\n`;
  const [before, after] = ["before", "after"].map((name) => run(`✔ race (100ms)\nℹ ${name} (0.3ms)${totals(1)}`));
  assert.equal(notTheSame([before], [after]), `Node's report can't be read for certain at "ℹ before (0.3ms)", so the two sides can't be compared`);
  for (const log of ["✔ built", "⚠ deprecated option"]) {
    const logged = run(`${log}\n✔ race (1ms)${totals(1)}`);
    assert.equal(logged.tests, null);
    assert.ok(notTheSame([logged], [logged]).includes(`at "${log}", so`), log);
  }
});

test("a stray check mark changes neither the reason nor the tests of another framework", () => {
  const output = [
    "test_a (m.C.test_a) ... ok",
    "✔ log",
    "thread 'main' panicked at src/a.rs:3:9:",
    "real panic message",
    "running 0 tests",
  ].join("\n");
  const parsed = read(output);
  assert.deepEqual(parsed.tests, identities(["test_a (m.C.test_a)"], "unittest"));
  assert.equal(parsed.why, "real panic message");
  assert.equal(parsed.none, false);
});

test("wrapped --test-name-pattern catches file-only unmatched Node output", () => {
  const wrapped = read("✔ a.test.mjs (1ms)\nℹ tests 1\nℹ suites 0\n", {
    command: ["env", "-S", "node --test --test-name-pattern=nope a.test.mjs"],
    failed: false,
  });
  assert.equal(wrapped.none, true);
});

test("an empty suite cannot stand in for a passing test", () => {
  const run = (a, b) => ({ ended: true, program: "node", ...read(`✔ ${a} (1ms)\n✔ ${b} (1ms)\nℹ tests 1\nℹ suites 1`) });
  assert.match(notTheSame([run("suite", "race")], [run("race", "suite")]), /an empty suite/);
  const skippedSuite = { ended: true, program: "node", ...read("﹣ s (1ms) # SKIP\n✔ race (1ms)\nℹ tests 1\nℹ suites 1\nℹ skipped 0\n") };
  assert.equal(skippedSuite.ambiguous, false);
  assert.equal(notTheSame([skippedSuite], [skippedSuite]), "");
  const emptyWithSkippedTest = { ended: true, program: "node", ...read("✔ s (1ms)\n﹣ t (1ms) # SKIP\n✔ race (1ms)\nℹ tests 2\nℹ suites 1\nℹ skipped 1\n") };
  assert.equal(emptyWithSkippedTest.ambiguous, true);
  assert.match(notTheSame([emptyWithSkippedTest], [emptyWithSkippedTest]), /an empty suite/);
});

const sides = (before, after) => ({ "case.test.mjs": `import test, { describe } from "node:test";\nimport { readdirSync, mkdirSync } from "node:fs";\nimport { state } from "./state.mjs";\nconst run = readdirSync(process.env.RUNS).length;\nmkdirSync(process.env.RUNS + "/" + run);\nif (state === "old") { ${before} } else { ${after} }\n` });
const BROKEN = 'test("race", () => { throw new Error("lost"); });';
const compareNode = (before, after, words = []) => check(checkout("old", "new", sides(before, after)), [6, 1, 0], ["node", "--test", ...words, "case.test.mjs"]);

const FIXED = 'test("race", () => {});';
const suite = (name, body) => `describe(${JSON.stringify(name)}, () => { ${body} });`;

for (const [what, before, after] of [
  ["multiline suites", suite("a\nb", BROKEN), suite("a\nc", FIXED)],
  ["literal separators", suite("a", "") + BROKEN.replace("race", "a > race"), suite("a", FIXED)],
  ["literal occurrence numbers", FIXED + BROKEN, FIXED + FIXED.replace("race", "race (2)")],
]) {
  test(`Node comparison distinguishes ${what}`, () => {
    const { status, said } = compareNode(before, after);
    assert.equal(status, 1, said);
    assert.match(said, /repeat before: 6 of 6 runs failed[\s\S]*repeat after: NOT PROVEN: without the change this didn't run:/);
  });
}

test("Node comparison accepts the same multiline suite on both sides", () => {
  const { status, said } = compareNode(suite("a\nb", BROKEN), suite("a\nb", FIXED));
  assert.equal(status, 0, said);
  assert.match(said, /repeat after: PROVEN:/);
});

for (const [how, wrap, skip] of [
  ["run directly", (words) => words],
  ["behind env -S", (words) => ["env", "-S", words.join(" ")], process.platform === "win32" && "Windows has no env"],
]) {
  test(`a JUnit report of Node tests ${how} names no tests, so it proves nothing`, { skip }, () => {
    const files = sides(BROKEN.replace("race", "removed failing test"), FIXED.replace("race", "different passing test"));
    const { status, said } = check(checkout("old", "new", files), [6, 1, 0], wrap(["node", "--test", "--test-reporter=junit", "case.test.mjs"]));
    assert.equal(status, 1, said);
    assert.match(said, /repeat before: 6 of 6 runs failed[\s\S]*repeat after: NOT PROVEN: its output doesn't name the tests that ran/);
  });
}

test("skipping an expected failure cannot prove a fix", () => {
  const control = 'test("control", () => {});';
  const { status, said } = compareNode(control + 'test("race", { expectFailure: true }, () => {});', control + 'test.skip("race", () => {});');
  assert.equal(status, 1, said);
  assert.match(said, /repeat before: 6 of 6 runs failed[\s\S]*NOT PROVEN: with the change this didn't run: race/);
});

test("skipping an executed TODO cannot hide an error after the test returns", () => {
  const run = (option) => `test("control", () => {}); test("race", { ${option}: true }, () => { setImmediate(() => { throw Error("lost"); }); });`;
  const { status, said } = check(checkout("old", "new", sides(run("todo"), run("skip"))), [6, 1, 0], ["node", "--test-reporter=spec", "case.test.mjs"]);
  assert.equal(status, 1, said);
  assert.match(said, /repeat before: 6 of 6 runs failed[\s\S]*NOT PROVEN: with the change this didn't run: race/);
});

test("a fix behind a TODO whose note holds a duration is proven", () => {
  const options = '{ todo: "takes (100ms)" }';
  const late = (body) => `test("race", ${options}, () => { ${body} }); describe("suite", () => { test("inner", () => {}); });`;
  const compare = (after) => check(checkout("old", "new", sides(late('setImmediate(() => { throw Error("lost"); });'), after)), [6, 1, 0], ["node", "--test-reporter=spec", "case.test.mjs"]).said;
  assert.match(compare(late("")), /repeat after: PROVEN: 6 of 6 runs failed without the change, 0 of 6 with it/);
  assert.match(compare(late("").replace("100ms", "200ms")), /NOT PROVEN: without the change this didn't run: race # takes \(200ms\)/);
});

test("a Node test named with a duration and # detail compares equal across runs", () => {
  const failing = 'test("race (100ms) # detail", () => { throw new Error("lost"); });';
  const passing = 'test("race (100ms) # detail", () => {});';
  const same = check(checkout("old", "new", sides(failing, passing)), [6, 1, 0], ["node", "--test-reporter=spec", "case.test.mjs"]);
  assert.equal(same.status, 0, same.said);
  assert.match(same.said, /repeat after: PROVEN: 6 of 6 runs failed without the change, 0 of 6 with it/);
  const withTodo = check(checkout("old", "new", sides(`${failing} test.todo("other");`, `${passing} test.todo("other");`)), [6, 1, 0], ["node", "--test-reporter=spec", "case.test.mjs"]);
  assert.equal(withTodo.status, 1, withTodo.said);
  assert.match(withTodo.said, /repeat after: NOT PROVEN: Node's report can't be read for certain at ".* race \(100ms\) # detail/);
  const renamed = check(checkout("old", "new", sides(failing, passing.replace("100ms", "200ms"))), [6, 1, 0], ["node", "--test-reporter=spec", "case.test.mjs"]);
  assert.equal(renamed.status, 1, renamed.said);
  assert.match(renamed.said, /repeat after: NOT PROVEN: without the change this didn't run: race \(200ms\) # detail/);
  const withSkippedSuite = check(checkout("old", "new", sides(`describe.skip("s", () => { test("inner", () => {}); }); ${BROKEN}`, `describe.skip("s", () => { test("inner", () => {}); }); ${FIXED}`)), [6, 1, 0], ["node", "--test-reporter=spec", "case.test.mjs"]);
  assert.equal(withSkippedSuite.status, 0, withSkippedSuite.said);
  assert.match(withSkippedSuite.said, /repeat after: PROVEN: 6 of 6 runs failed without the change, 0 of 6 with it/);
});

test("a test that is skipped, renamed or gone with the change is never proof", () => {
  const compare = (after, words = []) => compareNode(BROKEN, after, words).said;
  assert.match(compare(BROKEN.replace("test(", "test.todo(")), /NOT PROVEN: without the change this didn't run: race # TODO/);
  assert.match(compare(FIXED), /PROVEN: 6 of 6 runs failed without the change, 0 of 6 with it/);
  assert.match(compare('test("race", { skip: true }, () => {});'), /NOT PROVEN: with the change, the command ran no test/);
  const suites = (first) => `describe("a", () => { ${first} }); describe("b", () => { test("race", () => {}); });`;
  const gone = compareNode(suites(BROKEN), suites("")).said;
  assert.match(gone, /repeat before: 6 of 6 runs failed[\s\S]*NOT PROVEN: with the change this didn't run: a > race$/m);
  assert.match(compare('test("other", () => {});'), /NOT PROVEN: without the change this didn't run: other/);
  assert.match(compare(FIXED, ["--test-reporter=tap"]), /NOT PROVEN: its output doesn't name the tests that ran/);
  const later = compare('if (run === 0) test("race", () => {}); else test("race", { skip: true }, () => {});');
  assert.match(later, /NOT PROVEN: with the change, run 2 ran no test/);
  assert.match(compare('if (run % 2) test("calm", () => {}); test("race", () => {});'), /NOT PROVEN: with the change, not every run had the same tests: calm/);
});

test("Python counts as proof only when its output names the tests", () => {
  const python = process.platform === "win32" ? "python" : "python3";
  const files = { "case_test.py": 'import unittest\nold = "old" in open("state.mjs").read()\nclass T(unittest.TestCase):\n    def test_race(self):\n        self.assertFalse(old)\n' };
  assert.match(check(checkout("old", "new", files), [6, 3, 0], [python, "-m", "unittest", "case_test"]).said, /NOT PROVEN: its output doesn't name the tests that ran.* need -v/);
  const { status, said } = check(checkout("old", "new", files), [6, 3, 0], [python, "-m", "unittest", "-v", "case_test"]);
  assert.equal(status, 0, said);
  assert.match(said, /repeat before: {3}6x AssertionError: True is not false/);
  const setup = { "case_test.py": 'import unittest\nold = "old" in open("state.mjs").read()\nclass T(unittest.TestCase):\n    def setUp(self):\n        __import__("no_such_module" if old else "json")\n    def test_race(self):\n        pass\n' };
  assert.match(check(checkout("old", "new", setup), [6, 3, 0], [python, "-m", "unittest", "-v", "case_test"]).said, /NOT PROVEN: without the change the code doesn't load: ModuleNotFoundError: No module named 'no_such_module'/);
  const banner = { "case_test.py": 'import sys, unittest\nprint("✔ prepared", file=sys.stderr)\nold = "old" in open("state.mjs").read()\nclass T(unittest.TestCase):\n    def test_race(self):\n        self.assertFalse(old)\n' };
  const afterBanner = check(checkout("old", "new", banner), [6, 3, 0], [python, "-m", "unittest", "-v", "case_test"]);
  assert.equal(afterBanner.status, 0, afterBanner.said);
  assert.match(afterBanner.said, /repeat after: PROVEN: 6 of 6 runs failed without the change, 0 of 6 with it/);
});

test("skipping a Python test cannot prove a fix behind a passing Node test", () => {
  const python = process.platform === "win32" ? "python" : "python3";
  const files = {
    "control.test.mjs": 'import test from "node:test"; test("control", () => {});',
    "case_test.py": 'import unittest\nstate = open("state.mjs").read()\nclass T(unittest.TestCase):\n    @unittest.skipIf("skipped" in state, "no")\n    def test_race(self):\n        self.assertNotIn("old", state)\n',
    "both.mjs": `import { spawnSync } from "node:child_process";\nfor (const [program, ...words] of [[process.execPath, "--test", "--test-reporter=spec", "control.test.mjs"], [${JSON.stringify(python)}, "-m", "unittest", "-v", "case_test"]]) process.exitCode ||= spawnSync(program, words, { stdio: "inherit" }).status;\n`,
  };
  const skipped = check(checkout("old", "skipped", files), [6, 1, 0], ["node", "both.mjs"]);
  assert.equal(skipped.status, 1, skipped.said);
  assert.match(skipped.said, /repeat before: 6 of 6 runs failed[\s\S]*NOT PROVEN: with the change this didn't run: test_race \(case_test\.T[.\w]*\) \[unittest\]/);
  const fixed = check(checkout("old", "new", files), [6, 1, 0], ["node", "both.mjs"]);
  assert.equal(fixed.status, 0, fixed.said);
  assert.match(fixed.said, /repeat after: PROVEN: 6 of 6 runs failed without the change, 0 of 6 with it/);
});

test("a wrapper's second command is proven after a passing or an empty Node run", () => {
  const python = process.platform === "win32" ? "python" : "python3";
  const node = [process.execPath, "--test", "--test-reporter=spec"];
  const wrapper = (...commands) => `import { spawnSync } from "node:child_process";\nfor (const [program, ...words] of ${JSON.stringify(commands)}) process.exitCode ||= spawnSync(program, words, { stdio: "inherit" }).status;\n`;
  const files = {
    ...sides(BROKEN, FIXED),
    "control.test.mjs": 'import test from "node:test"; test("control", () => {});',
    "none.mjs": "",
    "case_test.py": 'import unittest\nclass T(unittest.TestCase):\n    def test_race(self):\n        self.assertNotIn("old", open("state.mjs").read())\n',
    "twice.mjs": wrapper([...node, "control.test.mjs"], [...node, "case.test.mjs"]),
    "empty.mjs": wrapper([...node, "--test-isolation=none", "none.mjs"], [python, "-m", "unittest", "-v", "case_test"]),
  };
  for (const file of ["twice.mjs", "empty.mjs"]) {
    const { status, said } = check(checkout("old", "new", files), [6, 1, 0], ["node", file]);
    assert.equal(status, 0, said);
    assert.match(said, /repeat after: PROVEN: 6 of 6 runs failed without the change, 0 of 6 with it/);
  }
});

test("removing a Node run that dies before its totals is no fix", () => {
  const python = process.platform === "win32" ? "python" : "python3";
  const files = {
    "case_test.py": "import unittest\nclass T(unittest.TestCase):\n    def test_calm(self):\n        pass\n",
    "dies.mjs": 'import test from "node:test"; test("control", () => {}); test("race", async () => { await new Promise((next) => setTimeout(next, 100)); process.exit(1); });',
    "both.mjs": `import { spawnSync } from "node:child_process";\nimport { state } from "./state.mjs";\nconst commands = [[${JSON.stringify(python)}, "-m", "unittest", "-v", "case_test"]];\nif (state === "old") commands.push([process.execPath, "--test-reporter=spec", "dies.mjs"]);\nfor (const [program, ...words] of commands) process.exitCode ||= spawnSync(program, words, { stdio: "inherit" }).status;\n`,
  };
  const { status, said } = check(checkout("old", "new", files), [6, 1, 0], ["node", "both.mjs"]);
  assert.equal(status, 1, said);
  assert.match(said, /repeat before: 6 of 6 runs failed[\s\S]*NOT PROVEN: Node's report can't be read for certain at "✔ control/);
});

test("output of many megabytes is read to its end", () => {
  const files = { "loud.mjs": 'const line = "é".repeat(99) + "\\n"; for (let i = 0; i < 30000; i++) process.stdout.write(line); process.stdout.write("x".repeat(3000000)); console.log("\\nrunning 1 test\\ntest late ... FAILED\\nthread panicked at a.rs:1:2:\\nthe last words"); process.exitCode = 101;' };
  const { said } = check(checkout("fine", undefined, files), [2, 2, 0], ["node", "loud.mjs"]);
  assert.match(said, /repeat now: 2 of 2 runs failed\nrepeat now: {3}2x the last words\n/);
  assert.ok(said.length < 200_000, "only the end of a failing run is shown");
});

test("a stopped repeat takes its running copies with it", { timeout: 60_000, skip: process.platform === "win32" && "Windows has no signals to catch" }, async () => {
  const repo = checkout("fine", undefined, { "wait.mjs": 'import { writeFileSync } from "node:fs"; writeFileSync(process.env.RUNS + "/" + process.pid, ""); setInterval(() => {}, 1000);' });
  const seen = mkdtempSync(join(scratch, "pids-"));
  const { NODE_TEST_CONTEXT: _, ...inherited } = process.env;
  const child = spawn(process.execPath, ["kept/check.mjs", "kept", "4", "1", "0", "node", "wait.mjs"], { cwd: repo, stdio: "ignore", env: { ...inherited, TMPDIR: scratch, RUNS: seen } });
  const closed = new Promise((done) => child.on("close", done));
  while (!readdirSync(seen).length) await new Promise((next) => setImmediate(next));
  child.kill("SIGTERM");
  assert.equal(await closed, 143);
  const [pid] = readdirSync(seen);
  const alive = () => { try { process.kill(Number(pid), 0); return true; } catch { return false; } };
  while (alive()) await new Promise((next) => setImmediate(next));
});
