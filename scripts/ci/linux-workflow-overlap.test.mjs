import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { requirePackage } from "../lib/packages.cjs";

const YAML = requirePackage("yaml");
const REPO = fileURLToPath(new URL("../../", import.meta.url));
const workflow = (name) => YAML.parse(readFileSync(join(REPO, ".github/workflows", name), "utf8")).jobs;
const linux = workflow("linux.yml");
const BUILDS = { "gpui-verify": "gpui-x64", "gpui-waits": "gpui-x64", "gpui-install": "gpui-x64", "gpui-verify-arm64": "gpui-arm64" };
const at = (steps, match) => steps.findIndex(match);
const waits = (steps) => at(steps, (step) => step.env?.BINS);
const holds = (condition, { inputs = {}, outputs = {}, build = "success", env = {}, display = "X11" }) => {
  const result = (name) => ({ result: name.startsWith("gpui-") ? build : name === "gate" ? "skipped" : "success", outputs });
  const js = condition.replace(/^\$\{\{|\}\}$/g, "").replace(/!cancelled\(\)|(?<!!)success\(\)/g, "true").replace(/\b(needs|steps)\.([\w-]+)/g, '$1["$2"]').replace(/([!=])=(?!=)/g, "$1==");
  const jobs = new Proxy({}, { get: (_, name) => result(name) });
  const prep = { outcome: "success", outputs: { has_loader: "true", has_wayland: "true" } };
  return new Function("needs", "steps", "inputs", "env", "matrix", "github", `return Boolean(${js});`)(jobs, { prep, "ci-package": prep }, { cpu: "", version: "", ...inputs }, env, { display }, {});
};

test("every Linux check starts beside its build, sets itself up first and only then waits for the binaries", () => {
  for (const [id, build] of Object.entries(BUILDS)) {
    const { env, needs, steps, permissions, "timeout-minutes": limit } = linux[id];
    assert.deepEqual(needs, ["gate", "identity"], `${id} doesn't wait for ${build} to end`);
    assert.deepEqual(needs, linux[build].needs, `${id} becomes ready in the same moment as ${build}`);
    assert.equal(env.CPU, linux[build].env.CPU);
    assert.deepEqual(permissions, { contents: "read" }, `${id} spends no REST budget on waiting`);
    const wait = waits(steps);
    assert.ok(wait > 0, `${id} waits`);
    assert.ok(steps[wait + 1].uses.startsWith("actions/download-artifact@"));
    assert.match(steps[wait + 2].run, /linux-bins\.tar\.zst/);
    for (const step of steps.slice(wait + 1)) assert.doesNotMatch(step.uses ?? "", /checkout|cache\/restore|setup-node|tune-runner|actions\/ubo/, `${id} sets up before it waits`);
    for (const step of steps.slice(0, wait)) assert.doesNotMatch(step.run ?? "", /linux-bins|package\.py/, `${id} needs no binaries before it waits`);
    assert.ok(limit > Number(steps[wait].env.WAIT_MINUTES) + 40, `${id} keeps time for its checks after the longest wait`);
  }
});

test("a check runs exactly when its build does", () => {
  const answers = ["true", "false"];
  for (const [id, build] of Object.entries(BUILDS)) {
    for (const cpu of ["", "x64", "arm64"]) for (const version of ["", "1.2.3"]) for (const choice of ["everything", "app"]) {
      for (const package_build of answers) for (const arm64_build of answers) for (const full of answers) for (const main_thread_waits of answers) {
        const scope = { inputs: { cpu, version, build: choice }, outputs: { package_build, arm64_build, full, main_thread_waits } };
        const checks = holds(linux[id].if, scope);
        if (checks) assert.ok(holds(linux[build].if, scope), `${id} would wait for a ${build} that never starts: ${JSON.stringify(scope)}`);
        const wanted = package_build === "true" && version === "" && choice === "everything" && holds(linux[build].if, scope)
          && (id !== "gpui-install" || full === "true") && (id !== "gpui-waits" || main_thread_waits === "true");
        assert.equal(checks, wanted, `${id}: ${JSON.stringify(scope)}`);
      }
    }
  }
});

test("a build that fails says so to the runners waiting for it, under a name only its own attempt uses", () => {
  assert.equal(linux.identity.outputs.started, "${{ steps.started.outputs.at }}");
  assert.equal(linux.identity.steps[0].id, "started");
  for (const [id, build] of Object.entries(BUILDS)) {
    const { env, with: { script } } = linux[id].steps[waits(linux[id].steps)];
    const [note, share] = linux[build].steps.slice(-2);
    assert.equal(note.if, "${{ !success() }}");
    assert.equal(share.if, "${{ !success() && steps.build-failed.outcome == 'success' }}");
    assert.equal(share.with.name, "linux-${{ env.CPU }}-build-failed-${{ github.run_attempt }}");
    assert.equal(env.BUILD_FAILED, share.with.name);
    assert.equal(env.BINS, linux[build].steps.find((step) => step.with?.name?.startsWith("linux-ci-bins-")).with.name);
    assert.equal(env.BUILT_SINCE, "${{ needs.identity.outputs.started }}");
    assert.equal(script, workflow("windows.yml")["gpui-x64"].steps.find((step) => step.env?.BINS).with.script, "windows-workflow-overlap.test.mjs runs this script");
  }
});

test("the main-thread recorder has a free machine to itself, and the smoke runners never start it", () => {
  const steps = linux["gpui-waits"].steps;
  assert.equal(steps, linux["gpui-verify"].steps);
  assert.equal(linux["gpui-waits"]["runs-on"], "ubuntu-24.04");
  assert.equal(linux["gpui-waits"]["continue-on-error"], true, "it only prints");
  assert.deepEqual(linux["gpui-waits"].strategy, linux["gpui-verify"].strategy);
  const smoke = steps.find((step) => step.id === "smoke");
  const recorder = steps.find((step) => step.name?.startsWith("Main-thread waits ("));
  const saves = steps.filter((step) => step.uses?.startsWith("actions/cache/save@"));
  assert.equal(saves.length, 3);
  for (const save of saves) assert.match(save.if, /env\.ONLY_WAITS != 'true'/);
  assert.match(steps.find((step) => step.uses === "./.github/actions/ubo-seed").with.save, /env\.ONLY_WAITS != 'true'/);
  for (const id of ["gpui-verify", "gpui-waits", "gpui-verify-arm64"]) for (const display of ["X11", "Wayland"]) {
    const { env } = linux[id];
    assert.deepEqual([smoke, recorder].map((step) => holds(step.if, { env, display })), id === "gpui-waits" ? [false, true] : [true, false], `${id} ${display}`);
  }
  assert.match(recorder.run, /mkdir -m 700 "\$HOME"\n\s*scripts\/linux\/main-thread-waits\.sh --warm /);
});

test("--warm finishes its own smoke run before the recorder starts, and records nothing when that run fails", (t) => {
  const rehearse = (warm, failing) => {
    const dir = mkdtempSync(join(tmpdir(), "linux-waits-"));
    t.after(() => rmSync(dir, { recursive: true, force: true }));
    const put = (path, text) => {
      mkdirSync(join(dir, path, ".."), { recursive: true });
      writeFileSync(join(dir, path), text);
      chmodSync(join(dir, path), 0o755);
    };
    mkdirSync(join(dir, "scripts/linux"), { recursive: true });
    cpSync(join(REPO, "scripts/linux/main-thread-waits.sh"), join(dir, "scripts/linux/main-thread-waits.sh"));
    put("scripts/linux/keyring-session", '#!/bin/bash\nexec "$@"\n');
    put("engine/manifest.json", '{"engine_key":"0123456789abcdef"}');
    for (const file of ["app.tar.xz", "app.so", "app.so.debug"]) put(file, "");
    put("bin/node", `#!/bin/bash
case "$*" in
  *"tripwire.mjs run"*smoke-gpui*) echo "record $XDG_DATA_HOME" >>"$LOG"; exit 9 ;;
  *smoke-gpui.mjs*) echo "warm-start $XDG_DATA_HOME" >>"$LOG"; /bin/sleep 0.3; echo warm-end >>"$LOG"; exit "$WARM_RC" ;;
esac
`);
    put("bin/dpkg-query", '#!/bin/bash\necho "install ok installed"\n');
    put("bin/readelf", '#!/bin/bash\necho "Build ID: abcdef"\n');
    put("bin/python3", "#!/bin/bash\necho 0123456789ab\n");
    for (const tool of ["tar", "curl", "sha256sum"]) put(`bin/${tool}`, "#!/bin/bash\nexit 0\n");
    const log = join(dir, "log");
    const result = spawnSync("bash", ["--norc", "scripts/linux/main-thread-waits.sh", ...(warm ? ["--warm"] : []), "--display", "x11", "--package", join(dir, "app.tar.xz"), "--app-library", join(dir, "app.so"), "--engine", join(dir, "engine"), "--out", join(dir, "out")], {
      cwd: dir, encoding: "utf8", timeout: 20000, env: { PATH: `${join(dir, "bin")}:${process.env.PATH}`, HOME: dir, TMPDIR: dir, LOG: log, WARM_RC: failing ? "3" : "0" },
    });
    assert.notEqual(result.status, 0);
    return { said: result.stdout + result.stderr, log: existsSync(log) ? readFileSync(log, "utf8").trim().split("\n") : [] };
  };
  const warm = rehearse(true, false).log;
  assert.deepEqual(warm.map((line) => line.split(" ")[0]), ["warm-start", "warm-end", "record"]);
  assert.notEqual(warm[0].split(" ")[1], warm[2].split(" ")[1], "the recorded run gets a data folder nobody used");
  assert.deepEqual(rehearse(false, false).log.map((line) => line.split(" ")[0]), ["record"]);
  const failed = rehearse(true, true);
  assert.deepEqual(failed.log.map((line) => line.split(" ")[0]), ["warm-start", "warm-end"]);
  assert.match(failed.said, /::error::the smoke run that warms the caches failed, so nothing was recorded/);
});
