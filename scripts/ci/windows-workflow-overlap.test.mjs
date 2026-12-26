import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { requirePackage } from "../lib/packages.cjs";

const YAML = requirePackage("yaml");

const REPO = fileURLToPath(new URL("../../", import.meta.url));
const workflow = () => YAML.parse(readFileSync(join(REPO, ".github/workflows/windows.yml"), "utf8"));

test("Windows build jobs start zstd compression in background and join before upload", (t) => {
  const { jobs } = workflow();
  for (const jobId of ["gpui-x64-build", "gpui-arm64-build"]) {
    const { steps } = jobs[jobId];
    const build = steps.find((step) => step.id === "build");
    const compress = steps.find((step) => step.name === "Compress Windows binaries");
    assert.match(build.run, /zstd\.started/);
    assert.match(build.run, /zstd -T0 -1 ardia_app_host\.dll ardia_app_host\.pdb ardia-update-verify\.exe ardia_update_verify\.pdb/);
    assert.match(compress.run, /zstd\.status/);
    const dir = mkdtempSync(join(tmpdir(), "win-zstd-join-"));
    t.after(() => rmSync(dir, { recursive: true, force: true }));
    mkdirSync(join(dir, "win-build"), { recursive: true });
    writeFileSync(join(dir, "win-build/zstd.started"), "");
    writeFileSync(join(dir, "win-build/zstd.log"), "compressed ok\n");
    writeFileSync(join(dir, "win-build/zstd.status"), "0\n");
    const ok = spawnSync("bash", ["-eo", "pipefail", "-c", compress.run], {
      encoding: "utf8",
      env: { ...process.env, RUNNER_TEMP: dir },
    });
    assert.equal(ok.status, 0, ok.stdout + ok.stderr);
    assert.match(ok.stdout, /compressed ok/);
    writeFileSync(join(dir, "win-build/zstd.status"), "1\n");
    const fail = spawnSync("bash", ["-eo", "pipefail", "-c", compress.run], {
      encoding: "utf8",
      env: { ...process.env, RUNNER_TEMP: dir },
    });
    assert.notEqual(fail.status, 0);
  }
});

test("Windows packaging overlaps dependency-check with make-installer and release-files with installer-check", () => {
  const { jobs } = workflow();
  for (const cpu of ["x64", "arm64"]) {
    const { steps } = jobs[`gpui-${cpu}`];
    const dep = jobs[cpu === "x64" ? "gpui-x64-build" : "gpui-arm64"].steps.find((step) => step.name === "Verify every DLL dependency");
    const installer = steps.find((step) => step.id === "installer");
    const check = steps.find((step) => step.id === "installer-check");
    const expectedUpload = cpu === "x64" ? "windows-release-${{ env.SLUG }}" : "windows-release-arm64";
    const releaseUpload = steps.find((step) => step.with?.name === expectedUpload);
    assert.match(dep.if, cpu === "x64" ? /env\.SMOKE == 'true'/ : /env\.FULL != 'true'/);
    assert.match(installer.run, /scripts\/windows\/dependency-check\.ps1/);
    assert.match(installer.run, /scripts\/windows\/make-installer\.ps1/);
    assert.match(check.run, /scripts\/windows\/release-files\.ps1/);
    assert.match(check.run, /scripts\/windows\/installer-check\.ps1/);
    assert.match(releaseUpload.if, /steps\.installer-check\.outcome == 'success'/);
    assert.equal(steps.some((step) => step.id === "release-files"), false);
  }
});

test("every Windows installer check runs once per CPU, and a release runs them on the installer it ships", () => {
  const { jobs } = workflow();
  const script = readFileSync(join(REPO, "scripts/windows/installer-check.ps1"), "utf8");
  const parts = ["1", "2", "3", "4", "5", "6"];
  assert.match(script, /\[ValidateSet\("all", "1", "2", "3", "4", "5", "6"\)\]\[string\[\]\]\$Shard = "all"/);
  assert.match(script, /function Test-InShard\(\[string\]\$part\) \{ return \$Shard -contains "all" -or \$Shard -contains \$part \}/);
  const cases = script.split("\n").filter((line) => /@\{.*Who = "/.test(line));
  assert.deepEqual(cases.map((line) => line.match(/@\{ Shard = "([1-4])"; Who = "/)?.[1]), ["2", "1", "3", "4"]);
  assert.match(script, /if \(-not \$cases\[-1\]\.Installs\) \{ Invoke-Quietly \$installer "the install after the update checks" \}/);
  assert.match(script, /if \(Test-InShard "6"\) \{ & \(Join-Path \$PSScriptRoot "installer\\blocked\.test\.ps1"\) \}/);
  assert.match(script, /\$cases = @\(\$cases \| Where-Object \{ Test-InShard \$_\.Shard \}\)/);
  const gates = [...script.matchAll(/Test-InShard ("?[^)\s]+)/g)].map((match) => match[1]);
  assert.deepEqual(gates, ["$_.Shard", '"6"', '"1"', '"5"']);
  assert.equal(script.match(/\$Shard\b/g).length, 3);
  for (const [cpu, runner] of [["x64", "windows-latest"], ["arm64", "windows-11-arm"]]) {
    const first = jobs[`gpui-${cpu}`].steps.find((step) => step.id === "installer-check");
    assert.equal(first.env.RELEASE_VERSION, "${{ inputs.version }}");
    assert.match(first.run, /if \(-not \$env:RELEASE_VERSION\) \{ scripts\/windows\/installer-check\.ps1 /);
    const update = jobs[`gpui-${cpu}-update`];
    assert.equal(update["runs-on"], runner);
    assert.match(update.if, /inputs\.version == ''/);
    const second = update.steps.at(-1);
    assert.equal(second.if, "${{ !cancelled() && steps.installer.outcome == 'success' }}");
    assert.match(first.run, /installer-check\.ps1 .* -Shard 1 \}$/m);
    assert.equal(second.env.CHECK_SHARD, "${{ matrix.shard }}");
    assert.match(second.run, /installer-check\.ps1 .* -Shard \$env:CHECK_SHARD$/);
    assert.equal(update.strategy["fail-fast"], false);
    const packaging = jobs[`gpui-${cpu}`].steps;
    const blocked = packaging.findIndex((step) => step.run === "scripts/windows/installer/blocked.test.ps1");
    assert.equal(packaging[blocked].if, "env.FULL == 'true' && inputs.version == ''");
    assert.ok(packaging.findIndex((step) => step.id === "prep") < blocked && blocked < packaging.findIndex((step) => step.env?.BINS));
    assert.deepEqual(["1", ...update.strategy.matrix.shard, "6"], parts);
    const app = (id) => jobs[id].steps.find((step) => step.id === "assemble").run;
    assert.equal(app(`gpui-${cpu}-update`), app(`gpui-${cpu}`));
    assert.match(update.steps.find((step) => step.id === "installer").run, /make-installer\.ps1 .* -FastCompression$/);

    const shipped = jobs[`gpui-${cpu}-installer`];
    assert.equal(shipped["runs-on"], runner);
    assert.deepEqual(shipped.needs, ["identity", `gpui-${cpu}`]);
    assert.match(shipped.if, new RegExp(`inputs\\.version != '' .*needs\\.gpui-${cpu}\\.result == 'success'`));
    assert.equal(shipped["continue-on-error"], undefined);
    assert.equal(shipped.strategy["fail-fast"], false);
    assert.deepEqual(shipped.strategy.matrix.shard.flatMap((shard) => shard.split(",")).sort(), parts);
    const download = shipped.steps.find((step) => step.uses?.startsWith("actions/download-artifact@"));
    assert.equal(download.with.name, "windows-release-${{ env.SLUG }}");
    assert.equal(shipped.env.SLUG, cpu);
    assert.ok(!shipped.steps.some((step) => step.run?.includes("make-installer.ps1 ")));
    const check = shipped.steps.at(-1);
    assert.match(check.run, /-windows-\$env:SLUG-setup\.exe"[\s\S]*\$recorded -cne "\$hash {2}\$name"[\s\S]*throw[\s\S]*Move-Item -LiteralPath \$shipped -Destination \$setup[\s\S]*installer-check\.ps1 -Setup \$setup -Shard \(\$env:CHECK_SHARD -split ","\)$/m);
  }
  const release = YAML.parse(readFileSync(join(REPO, ".github/workflows/release.yml"), "utf8")).jobs;
  assert.equal(release["windows-sign"].if, "${{ !cancelled() && needs.windows.result == 'success' }}");
  assert.equal(release.windows.uses, "./.github/workflows/windows.yml");
});

test("test runners finish their setup before they wait, and the build hands over its binaries before it saves caches", () => {
  const { jobs } = workflow();
  for (const cpu of ["x64", "arm64"]) {
    const build = jobs[`gpui-${cpu}-build`].steps;
    const at = (steps, match) => steps.findIndex(match);
    const upload = at(build, (step) => step.with?.name === `windows-${cpu}-bins`);
    assert.ok(upload > 0 && upload < at(build, (step) => step.uses === "./.github/actions/rust-cache-save"));
    const [note, share] = build.slice(-2);
    assert.equal(note.if, "${{ !success() }}");
    assert.equal(share.with.name, "windows-${{ env.SLUG }}-build-failed-${{ github.run_attempt }}");
    for (const id of [`gpui-${cpu}`, `gpui-${cpu}-update`, ...(cpu === "x64" ? ["gpui-x64-smoke"] : [])]) {
      const { env, steps } = jobs[id];
      const wait = at(steps, (step) => step.env?.BINS);
      assert.equal(env.SLUG, cpu);
      assert.ok(env.PACKAGE_BUILD);
      assert.equal(steps[wait].env.BINS, "windows-${{ env.SLUG }}-bins");
      assert.equal(steps[wait].env.BUILD_FAILED, share.with.name);
      assert.equal(steps[wait].env.BUILT_SINCE, "${{ needs.identity.outputs.started }}");
      assert.ok(jobs[id].needs.includes("identity") && jobs.identity.outputs.started);
      assert.ok(Number(steps[wait].env.WAIT_MINUTES) > jobs[`gpui-${cpu}-build`]["timeout-minutes"], "the wait outlasts the build");
      assert.ok(jobs[id]["timeout-minutes"] > Number(steps[wait].env.WAIT_MINUTES) + 30);
      assert.equal(steps[wait + 1].with.name, `windows-${cpu}-bins`);
      assert.equal(steps[wait + 2].id, "bins");
      for (const step of steps.slice(wait)) assert.doesNotMatch(step.uses ?? "", /checkout|cache\/restore|setup-node/);
      assert.match(steps.find((step) => step.id === "assemble").if, /steps\.bins\.outcome == 'success'/);
    }
  }
});

test("the wait for a build's binaries ends when they arrive, when the build fails or at its limit", async () => {
  const { script } = workflow().jobs["gpui-x64"].steps.find((step) => step.env?.BINS).with;
  const claims = Buffer.from(JSON.stringify({ scp: "Actions.Other Actions.Results:run-id:job-id" })).toString("base64url");
  const wait = async (replies, minutes = "50") => {
    const env = { ACTIONS_RUNTIME_TOKEN: `h.${claims}.s`, ACTIONS_RESULTS_URL: "https://results.test/", BINS: "windows-x64-bins", BUILD_FAILED: "windows-x64-build-failed-2", BUILT_SINCE: "2026-12-26T10:00:00Z", WAIT_MINUTES: minutes };
    let now = 0;
    const calls = [];
    const failures = [];
    const fetch = async (url, options) => {
      calls.push([url.href, JSON.parse(options.body), options.headers.authorization]);
      const reply = replies[Math.min(calls.length, replies.length) - 1];
      if (reply instanceof Error) throw reply;
      return typeof reply === "number" ? { ok: false, status: reply } : { ok: true, json: async () => (reply ? { artifacts: reply.map((entry) => ({ created_at: "2026-12-26T10:02:00.5Z", ...(typeof entry === "string" ? { name: entry } : entry) })) } : {}) };
    };
    const run = new Function("process", "core", "fetch", "setTimeout", "Date", `return (async () => {${script}})();`);
    await run({ env }, { info() {}, setFailed: (message) => failures.push(message) }, fetch, (resolve, ms) => { now += ms; resolve(); }, { now: () => now, parse: Date.parse });
    return { calls, failures };
  };
  const arrived = await wait([null, new Error("reset"), 503, ["windows-arm64-bins"], ["windows-x64-bins"]]);
  assert.deepEqual([arrived.calls.length, arrived.failures], [5, []]);
  assert.deepEqual(arrived.calls[0], [
    "https://results.test/twirp/github.actions.results.api.v1.ArtifactService/ListArtifacts",
    { workflow_run_backend_id: "run-id", workflow_job_run_backend_id: "job-id" }, `Bearer h.${claims}.s`,
  ]);
  const old = { name: "windows-x64-bins", created_at: "2026-12-26T09:50:00Z" };
  assert.equal((await wait([[old], [old], ["windows-x64-bins"]])).calls.length, 3, "re-running every job never tests the last attempt's binaries");
  assert.match((await wait([[old], [old, "windows-x64-build-failed-2"]])).failures.join(), /build failed/);
  const bins = (minute) => ({ name: "windows-x64-bins", created_at: `2026-12-26T10:${minute}:00Z` });
  const failure = (attempt, minute, cpu = "x64") => ({ name: `windows-${cpu}-build-failed-${attempt}`, created_at: `2026-12-26T10:${minute}:00Z` });
  const reused = await wait([[bins("02"), failure(1, "03", "arm64")]]);
  assert.deepEqual([reused.calls.length, reused.failures], [1, []], "re-running only a test job reuses the binaries of the build that passed");
  const retried = await wait([[bins("02"), failure(1, "03")], [failure(1, "03")], [bins("09"), failure(1, "03")]]);
  assert.deepEqual([retried.calls.length, retried.failures], [3, []], "binaries of an attempt that failed after its upload wait for the retried build");
  const again = await wait([[bins("02"), failure(1, "03")], [bins("09"), failure(1, "03"), failure(2, "10")]]);
  assert.equal(again.calls.length, 2);
  assert.match(again.failures.join(), /build failed/, "this attempt's failure counts even when its binaries arrived");
  const failed = await wait([["windows-x64-build-failed-1"], ["windows-x64-build-failed-2"]]);
  assert.equal(failed.calls.length, 2, "an earlier attempt's failure is ignored");
  assert.match(failed.failures.join(), /build failed/);
  const late = await wait([null], "2");
  assert.match(late.failures.join(), /didn't arrive in 2 minutes/);
  assert.equal(late.calls.length, 61, "one look every 2 seconds for 2 minutes");
});

test("Arm64 test runners repeat the Defender exclusions before they install anything", () => {
  const { jobs } = workflow();
  for (const id of ["gpui-arm64", "gpui-arm64-update"]) {
    const { steps } = jobs[id];
    const retry = steps.findIndex((step) => step.run?.endsWith('defender-exclusions.ps1"'));
    assert.ok(retry > steps.findIndex((step) => step.id === "prep"));
    assert.ok(retry < steps.findIndex((step) => /blocked\.test\.ps1|installer-check\.ps1/.test(step.run ?? "")));
    assert.ok(retry < steps.findIndex((step) => step.env?.BINS), "the runner is idle while it waits for the build");
    assert.deepEqual([steps[retry]["continue-on-error"], steps[retry]["timeout-minutes"], steps[retry].shell], [true, 1, "powershell"]);
  }
});
