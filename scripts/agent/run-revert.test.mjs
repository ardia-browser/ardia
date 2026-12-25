import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import "../lib/scratch-git.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const notWindows = { skip: process.platform === "win32" && "drives bash scripts" };
const scratch = realpathSync(mkdtempSync(join(tmpdir(), "agent-run-revert-")));
test.after(() => rmSync(scratch, { recursive: true, force: true }));

const [bin, repo, origin, ghLog, ciLog, ciStatus] = ["bin", "repo", "origin.git", "gh.log", "ci.log", "ci.result"].map((name) => join(scratch, name));
const git = (...args) => execFileSync("git", ["-C", repo, "-c", "user.name=t", "-c", "user.email=t@t", ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
const put = (path, text) => {
  mkdirSync(dirname(join(repo, path)), { recursive: true });
  writeFileSync(join(repo, path), text);
};
const TEST_COMMAND = ["bash", "test.sh"];

if (process.platform !== "win32") {
  mkdirSync(bin);
  writeFileSync(
    join(bin, "gh"),
    `#!/bin/bash
echo "$*" >> "${ghLog}"
case "$*" in
  "auth token") ;;
  *dispatches*)
    for word in "$@"; do
      case "$word" in "inputs[sha]="*) sha=\${word#*=} ;; "inputs[command]="*) command=\${word#*=} ;; esac
    done
    tree=$(mktemp -d "${scratch}/ci.XXXXXX")
    git clone -q "${origin}" "$tree/checkout" 2>/dev/null && git -C "$tree/checkout" fetch -q origin "$sha" && git -C "$tree/checkout" checkout -q "$sha"
    if (cd "$tree/checkout" && bash -c "$command") > "${ciLog}" 2>&1; then echo success; else echo failure; fi > "${ciStatus}"
    echo '{"workflow_run_id": 5150, "html_url": "https://example.invalid/runs/5150"}' ;;
  *"actions/runs/5150 --jq"*) echo "completed $(cat "${ciStatus}")" ;;
  "run view 5150 --log") cat "${ciLog}" ;;
  *) exit 1 ;;
esac
`,
  );
  chmodSync(join(bin, "gh"), 0o755);
  for (const name of ["agent/run", "agent/revert-check", "agent/deadline", "lib/current-copy.sh"]) {
    mkdirSync(dirname(join(repo, "scripts", name)), { recursive: true });
    copyFileSync(join(here, "..", name), join(repo, "scripts", name));
  }
  put("src/limit.txt", "10\n");
  put("src/unrelated.txt", "same\n");
  put("test.sh", "[ -s src/limit.txt ]\n");
  execFileSync("git", ["init", "-q", "--bare", "-b", "main", origin]);
  git("init", "-q", "-b", "main");
  git("add", ".");
  git("commit", "-q", "-m", "init");
  git("remote", "add", "origin", origin);
  git("push", "-q", "-u", "origin", "main");
  git("switch", "-q", "-c", "topic");
}

function fresh(files) {
  git("checkout", "-q", "-f", "topic");
  git("reset", "-q", "--hard", "main");
  git("clean", "-qfd");
  for (const [path, text] of Object.entries(files)) put(path, text);
}

function agentRun(...args) {
  for (const file of [ghLog, ciLog, ciStatus]) rmSync(file, { force: true });
  const { CI: _, AC_LOCKED_AS: __, ...inherited } = process.env;
  const result = spawnSync(join(repo, "scripts", "agent", "run"), args, {
    cwd: repo,
    encoding: "utf8",
    timeout: 60_000,
    env: { ...inherited, PATH: `${bin}:${process.env.PATH}`, AC_RUN_FIRST_POLL: "0", AC_RUN_HOSTS: "", AC_RUN_MIN_FREE_GB: "0" },
  });
  const calls = existsSync(ghLog) ? readFileSync(ghLog, "utf8").split("\n") : [];
  return { ...result, said: existsSync(ciLog) ? readFileSync(ciLog, "utf8") : "", dispatch: calls.find((line) => line.includes("dispatches")) };
}

const FIX = { "src/limit.txt": "20\n", "test.sh": 'echo "limit $(cat src/limit.txt)"; [ "$(cat src/limit.txt)" = 20 ]\n' };

test("a test that passes with the fix and fails without it is proven, whether the fix is committed or not", notWindows, () => {
  fresh(FIX);
  for (const committed of [false, true]) {
    if (committed) git("commit", "-qam", "fix");
    const { status, stderr, said, dispatch } = agentRun("--fail-on-revert", "./src/", "--runner", "ubuntu", "--", ...TEST_COMMAND);
    assert.equal(status, 0, stderr + said);
    assert.match(said, /limit 20\n[\s\S]*reverted src\/limit\.txt\n[\s\S]*\(2 lines reverted\)[\s\S]*limit 10\n[\s\S]*fail-on-revert: PROVEN/);
    assert.match(dispatch, /inputs\[command\]=bash \.agent-revert\/check \.agent-revert bash test\.sh /);
  }
  assert.equal(readFileSync(join(repo, "src/limit.txt"), "utf8"), "20\n", "the fix stays here");
  assert.equal(git("status", "--porcelain"), "", "nothing is left in this checkout");
});

test("an edit of the same length as what was committed in the same second still reaches CI", notWindows, () => {
  fresh({});
  const second = Math.floor(Date.now() / 1000) - 60;
  const limit = join(repo, "src/limit.txt");
  utimesSync(limit, second, second);
  git("update-index", "--refresh");
  put("src/limit.txt", "20\n");
  utimesSync(limit, second, second);
  utimesSync(join(repo, ".git/index"), second, second);
  const { status, stderr, said } = agentRun("--ci", "--runner", "ubuntu", "--", "cat", "src/limit.txt");
  assert.equal(status, 0, stderr);
  assert.equal(said, "20\n");
});

test("a revert that changes no line is refused before anything is sent", notWindows, () => {
  fresh(FIX);
  for (const paths of [["src/unrelated.txt"], ["src/no-such-file"], ["src/limit.txt", "src/unrelated.txt"], ["src/*.txt"]]) {
    const { status, stderr, dispatch } = agentRun(...paths.flatMap((path) => ["--fail-on-revert", path]), "--", ...TEST_COMMAND);
    assert.equal(status, 1, stderr);
    assert.match(stderr, /would revert no line.*Nothing was sent/);
    assert.equal(dispatch, undefined);
  }
  fresh({});
  chmodSync(join(repo, "src/limit.txt"), 0o755);
  const mode = agentRun("--fail-on-revert", "src/limit.txt", "--", ...TEST_COMMAND);
  assert.match(mode.stderr, /would revert no line/, "a changed file mode is no line");
  chmodSync(join(repo, "src/limit.txt"), 0o644);
});

test("a revert the check itself finds empty is refused there, too", notWindows, () => {
  const folder = mkdtempSync(join(scratch, "check-"));
  execFileSync("git", ["init", "-q", folder]);
  mkdirSync(join(folder, ".agent-revert"));
  copyFileSync(join(here, "revert-check"), join(folder, ".agent-revert/check"));
  writeFileSync(join(folder, ".agent-revert/patch"), "");
  execFileSync("git", ["-C", folder, "add", "."]);
  const { status, stdout } = spawnSync("bash", [".agent-revert/check", ".agent-revert", "false"], { cwd: folder, encoding: "utf8" });
  assert.equal(status, 1);
  assert.match(stdout, /NOT PROVEN: the revert changes no line/);
  assert.equal(existsSync(join(folder, ".agent-revert")), false);
});

test("a test that still passes without the fix fails the run", notWindows, () => {
  fresh({ ...FIX, "test.sh": "[ -s src/limit.txt ]\n# changed\n" });
  const { status, stderr, said } = agentRun("--fail-on-revert", "src", "--", ...TEST_COMMAND);
  assert.equal(status, 1, stderr);
  assert.match(said, /NOT PROVEN: the command still passes without the fix/);
  assert.match(stderr, /CI run failed/);
});

test("a command that fails with the fix, can't run, or no longer compiles proves nothing", notWindows, () => {
  const cases = [
    ["exit 3\n", /already fails with the fix \(exit 3\)/],
    ['[ "$(cat src/limit.txt)" = 20 ] || no-such-program\n', /didn't run to its end \(exit 127\)/],
    ['[ "$(cat src/limit.txt)" = 20 ] || { echo "error: could not compile \\`demo\\` (lib test) due to 1 previous error" >&2; exit 101; }\n', /doesn't build, so the test never ran/],
    ['[ "$(cat src/limit.txt)" = 20 ] || { echo "error: failed to run custom build command for \`demo v0.1.0\`" >&2; exit 101; }\n', /doesn't build, so the test never ran/],
    ['[ "$(cat src/limit.txt)" = 20 ] || { echo "error: no test target named \`one\` in default-run packages" >&2; exit 101; }\n', /doesn't build, so the test never ran/],
    ['[ "$(cat src/limit.txt)" = 20 ] || exec scripts/agent/deadline --timeout 1 -- sleep 60\n', /ran out of time \(exit 124\)/],
  ];
  for (const [script, expected] of cases) {
    fresh({ ...FIX, "test.sh": script });
    const { status, said } = agentRun("--fail-on-revert", "src", "--", ...TEST_COMMAND);
    assert.equal(status, 1, said);
    assert.match(said, expected);
    assert.doesNotMatch(said, /: PROVEN/);
  }
});

test("a failing cargo test is proof, although it exits like a failed build", notWindows, () => {
  for (const last of ["error: test failed, to rerun pass \\`--lib\\`", "error: 2 targets failed:"]) {
    fresh({ ...FIX, "test.sh": `[ "$(cat src/limit.txt)" = 20 ] || { echo "error: the page said no"; echo "${last}" >&2; exit 101; }\n` });
    const { status, said } = agentRun("--fail-on-revert", "src", "--", ...TEST_COMMAND);
    assert.equal(status, 0, said);
    assert.match(said, /: PROVEN: .*\(exit 101,/);
  }
});

test("a revert that takes the test itself away proves nothing, however the command reaches it", notWindows, () => {
  const added = "import pathlib, sys\nsys.exit(pathlib.Path('src/limit.txt').read_text() != '20\\n')\n";
  const cases = [
    [["python3", "src/test_fix.py"]],
    [["env", "PYTHONPATH=.", "python3", "-m", "src.test_fix"]],
    [["bash", "-c", 'python3 "$0/test_fix.py"', "src/tests"], "src/tests/test_fix.py"],
    [TEST_COMMAND, "src/test_fix.py", "python3 ./src/test_fix.py\n"],
    [TEST_COMMAND, "src/test_fix.py", 'python3 "$PWD/src/test_fix.py"\n'],
    [TEST_COMMAND, "src/test_fix.py", "PYTHONPATH=src python3 -c 'import test_fix'\n"],
    [TEST_COMMAND, "src/tests/test_fix.py", "ls src/tests >/dev/null && python3 src/tests/*.py\n"],
    [TEST_COMMAND, "src/test_fix.py", "mkdir -p src/src; cp src/limit.txt src/src/; cd src && python3 test_fix.py\n"],
  ];
  for (const [command, file = "src/test_fix.py", script = "true\n"] of cases) {
    fresh({ "src/limit.txt": "20\n", [file]: added, "test.sh": script });
    const { status, said } = agentRun("--fail-on-revert", "src", "--", ...command);
    const which = `${command.join(" ")}: ${script}${said}`;
    assert.equal(status, 1, which);
    assert.ok(said.includes(`NOT PROVEN: the revert removes ${file}, and without the fix something couldn't open it`), which);
    assert.doesNotMatch(said, /: PROVEN/, which);
  }
});

test("a command that checks for a removed file itself still proves the fix, whatever else is missing", notWindows, () => {
  const others = ["src/fix.txt.bak", "other/src/fix.txt", "src/fix.txt-old", "my-fix.txt", "src/fix.txt/part"];
  for (const command of [["bash", "-c", "[ -e src/fix.txt ]"], ["test", "-e", "src/fix.txt"], ["bash", "-c", "echo 'the limit is not found'; [ -e src/limit.py ]"], ["bash", "-c", `cat ${others.join(" ")}; [ -e src/fix.txt ]`], TEST_COMMAND]) {
    fresh({ "src/fix.txt": "new\n", "src/limit.py": "\n", "test.sh": `cat ${others.join(" ")} >&2; [ -e src/fix.txt ]\n` });
    const { status, said } = agentRun("--fail-on-revert", "src/fix.txt", "--fail-on-revert", "src/limit.py", "--", ...command);
    assert.equal(status, 0, `${command.join(" ")}: ${said}`);
    assert.match(said, /: PROVEN/);
  }
});

test("new, deleted and binary files are reverted, and neither run sees the check's own files", notWindows, () => {
  fresh({ "src/new.txt": "new\n", "src/blob.bin": Buffer.from([0, 1, 2, 255]), "test.sh": 'git ls-files | grep -q agent-revert && exit 9; [ ! -e .agent-revert ] || exit 9; [ -e src/new.txt ] && [ -e src/blob.bin ] && [ ! -e src/unrelated.txt ]\n' });
  rmSync(join(repo, "src/unrelated.txt"));
  const { status, stderr, said } = agentRun("--fail-on-revert", "src", "--", ...TEST_COMMAND);
  assert.equal(status, 0, stderr + said);
  assert.match(said, /PROVEN: .*\(exit 1,/);
});

test("arguments with spaces and quotes reach both runs unchanged", notWindows, () => {
  fresh({ ...FIX, "test.sh": 'printf "[%s]" "$@"; echo; [ "$(cat src/limit.txt)" = 20 ]\n' });
  const { status, said } = agentRun("--fail-on-revert", "src", "--", ...TEST_COMMAND, "two words", "it's $HOME");
  assert.equal(status, 0, said);
  assert.equal(said.split("[two words][it's $HOME]\n").length, 3, said);
});

test("--fail-on-revert refuses --local, --artifact and paths outside the repository", notWindows, () => {
  fresh(FIX);
  for (const args of [["--local", "--fail-on-revert", "src"], ["--artifact", "src/limit.txt", "--fail-on-revert", "src"], ["--host", "mini9", "--fail-on-revert", "src", "--artifact", "out"], ...["", ".", "./", "/etc", "../x", "src/../.."].map((path) => ["--fail-on-revert", path]), ["--fail-on-revert"]]) {
    const { status, stderr, dispatch } = agentRun(...args, "--", "true");
    assert.equal(status, 64, `${JSON.stringify(args)}: ${stderr}`);
    assert.match(stderr, /--fail-on-revert/);
    assert.equal(dispatch, undefined);
  }
});
