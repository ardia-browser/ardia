import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { globSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { requirePackage } from "../lib/packages.cjs";

const { parse } = requirePackage("yaml");

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const read = (path) => readFileSync(`${ROOT}${path}`, "utf8");
const workflow = (name) => parse(read(`.github/workflows/${name}`), { merge: true });

test("Windows Defender exclusions run in Windows PowerShell, since pwsh loads them through a slow compatibility session", () => {
  const slow = ({ run = "", shell }) => /\bAdd-MpPreference\b/.test(run) && shell !== "powershell" && !/\bpowershell\.exe\b/.test(run);
  assert.ok(slow({ shell: "pwsh", run: "Add-MpPreference -ExclusionPath $paths" }));
  assert.ok(slow({ run: "Add-MpPreference -ExclusionPath $paths" }));
  assert.ok(!slow({ shell: "bash", run: "cat <<'PS' >a.ps1\nAdd-MpPreference\nPS\npowershell.exe -File a.ps1" }));
  const steps = globSync([".github/workflows/*.yml", ".github/actions/*/action.yml"], { cwd: ROOT }).flatMap((file) => {
    const { jobs, runs } = parse(read(file), { merge: true });
    return Object.entries(jobs ?? { action: runs }).flatMap(([job, { steps: listed = [] }]) => listed.map((step) => ({ ...step, where: `${file} ${job}` })));
  });
  assert.ok(steps.filter(({ run = "" }) => run.includes("Add-MpPreference")).length >= 5);
  assert.deepEqual(steps.filter(slow).map(({ where }) => where), []);
});

test("vouch commands never share a concurrency group, which would drop all but the newest one waiting", () => {
  const { concurrency, jobs } = workflow("vouch-manage.yml");
  assert.equal(concurrency, undefined);
  for (const [name, job] of Object.entries(jobs)) assert.equal(job.concurrency, undefined, name);
});

test("a Mac engine seed chunk counts as finished only when its build succeeded", () => {
  const { jobs } = workflow("engine-seed-mac.yml");
  const [job] = Object.values(jobs);
  const built = "steps.build.outputs.result == 'built'";
  assert.equal(job.outputs.done, `\${{ ${built} }}`);
  const pack = job.steps.find(({ run = "" }) => run.includes("'--complete'"));
  assert.ok(pack.run.includes(`${built} && '--complete'`));
  const finished = job.steps.find(({ with: { name = "" } = {} }) => name.endsWith("}}-index"));
  assert.ok(finished.if.includes(built), finished.if);
});

test("a Mac engine tree's index is uploaded only after every part it lists", () => {
  for (const file of ["engine-ci.yml", "engine-seed-mac.yml"]) {
    const uploads = Object.values(workflow(file).jobs)
      .map(({ steps }) => steps.filter(({ uses = "", with: { path = "" } = {} }) => uses.startsWith("actions/upload-artifact@") && /MAC_(?:PARTS|INDEX)/.test(path)))
      .find((steps) => steps.length);
    const isIndex = ({ with: { path } }) => path.includes("MAC_INDEX");
    const parts = uploads.filter((step) => !isIndex(step));
    assert.ok(parts.length >= 2, `${file} uploads its parts`);
    assert.ok(uploads.some(isIndex), `${file} uploads its index`);
    for (const index of uploads.filter(isIndex)) {
      assert.ok(uploads.indexOf(index) >= parts.length, `${file} uploads the index last`);
      const needs = (id) => index.if.includes(`steps.${id}.outcome == 'success'`);
      assert.ok(!/\b(?:always|cancelled)\(\)/.test(index.if) || parts.every(({ id }) => needs(id)), `${file}: ${index.if}`);
    }
  }
});

test("every Windows engine step that runs gn or a compiler mounts the toolchain's case-insensitive view first", () => {
  const code = (path) => read(path).split("\n").filter((line) => !/^\s*#/.test(line)).join("\n");
  for (const step of ["scripts/windows/engine/02-gn-args.sh", "scripts/windows/engine/05-build.sh", "scripts/windows/engine/06-package.sh"]) {
    const text = code(step);
    const mount = text.indexOf("scripts/windows/engine/toolchain-mount.sh");
    const tool = text.search(/^[^"'\n]*\b(?:gn gen|gn args|autoninja|siso|ninja|llvm-\w+|lld-link|makensis)\b/m);
    assert.ok(mount >= 0, `${step} mounts the toolchain`);
    assert.ok(tool < 0 || mount < tool, `${step} mounts the toolchain before it runs a tool`);
  }
});

test("a Windows engine job reinstalls a package dpkg only half knows, and skips apt when all are installed", () => {
  const install = read("scripts/engine/ci/tree.sh").match(/^win_packages\(\) \{\n[\s\S]*?\n\}$/m)?.[0];
  assert.ok(install, "tree.sh defines win_packages");
  const asked = (status) => {
    const stubs = `dpkg-query() { [ "$4" != fuse3 ] || { ${status}; return; }; echo 'install ok installed'; }\nsudo() { echo "$*"; }`;
    const run = spawnSync("bash", ["-euo", "pipefail", "-c", `${stubs}\n${install}\nwin_packages`], { encoding: "utf8" });
    assert.equal(run.status, 0, run.stderr);
    return run.stdout.includes("apt-get");
  };
  assert.equal(asked("echo 'install ok installed'"), false);
  for (const status of ["echo 'install ok unpacked'", "echo 'deinstall ok config-files'", "return 1"]) assert.equal(asked(status), true, status);
});

function announced(t, { run }) {
  const dir = mkdtempSync(join(tmpdir(), "engine-notice-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const summary = join(dir, "summary.md");
  const { status, stdout, stderr } = spawnSync("bash", ["--norc", "-e", "-c", run], { encoding: "utf8", env: { PATH: process.env.PATH, GITHUB_STEP_SUMMARY: summary } });
  assert.equal(status, 0, stderr);
  return { notice: stdout, summary: readFileSync(summary, "utf8") };
}

test("a pull request whose engine build waits for /engine says so in a notice and the job summary", async (t) => {
  const { steps } = workflow("engine-ci.yml").jobs.gate;
  const { script } = steps.find(({ id }) => id === "decide").with;
  const AsyncFunction = (async () => {}).constructor;
  const decide = async ({ permission = "read", base = "main", head = "a" } = {}) => {
    const outputs = {};
    const summary = { addRaw: () => summary, write: async () => {} };
    const core = { setOutput: (name, value) => (outputs[name] = value), info: () => {}, summary };
    const pull = { number: 5, user: { login: "engine-notice-stranger" }, base: { ref: base }, head: { sha: head } };
    const github = {
      rest: { pulls: { get: async () => ({ data: pull }) }, repos: { getCollaboratorPermissionLevel: async () => ({ data: { permission } }) } },
      paginate: async () => [],
    };
    const context = { repo: { owner: "o", repo: "r" }, payload: { pull_request: { number: 5, head: { sha: "a" } } } };
    await new AsyncFunction("require", "process", "github", "context", "core", script)(createRequire(import.meta.url), { env: { GITHUB_WORKSPACE: ROOT } }, github, context, core);
    return outputs;
  };
  assert.deepEqual(await decide(), { run: "false", awaiting: "true" });
  assert.deepEqual(await decide({ permission: "write" }), { run: "true" });
  assert.deepEqual(await decide({ base: "release" }), { run: "false" });
  assert.deepEqual(await decide({ head: "b" }), { run: "false" });

  const step = steps.find((entry) => entry.if === "steps.decide.outputs.awaiting == 'true'");
  assert.ok(step, "the gate announces a build that waits for /engine");
  const { notice, summary } = announced(t, step);
  assert.match(notice, /^::notice::Engine build skipped — comment \/engine to trigger a build\b/);
  assert.match(summary, /^Engine build skipped — comment `\/engine` to trigger a build\b/);

  const draft = steps.find(({ id }) => id === "draft").with.script;
  assert.match(draft, /core\.notice\("[^"]*comment \/engine/);
  assert.match(draft, /core\.summary\.addRaw\("[^"]*`\/engine`/);
});

test("a pull request says that engine builds and /engine are off while ENGINE_CI_ENABLED isn't true", (t) => {
  const { checks, gate } = workflow("engine-ci.yml").jobs;
  assert.ok(gate.if.startsWith("vars.ENGINE_CI_ENABLED == 'true' && "), gate.if);
  const step = checks.steps.find((entry) => entry.if === "github.event_name == 'pull_request' && vars.ENGINE_CI_ENABLED != 'true'");
  assert.ok(step, "Engine CI's checks announce that the gate is off");
  const { notice, summary } = announced(t, step);
  assert.match(notice, /^::notice::Engine build skipped — /);
  for (const text of [notice, summary]) {
    for (const part of ["Engine build skipped", "/engine", "ENGINE_CI_ENABLED", "gh workflow run engine-ci.yml --ref <branch>"]) assert.ok(text.includes(part), part);
  }
});
