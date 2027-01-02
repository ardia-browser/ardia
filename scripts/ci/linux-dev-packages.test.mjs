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
const STUCK = 300_000;

const parseOutput = (file) => Object.fromEntries(
  readFileSync(file, "utf8").trim().split("\n").filter(Boolean).map((line) => line.split(/=(.*)/s).slice(0, 2)),
);

test("linux-dev-packages.sh --print-packages prints the exact package list for dev, runtime, and NEED_MOLD=0", { skip: process.platform === "win32" }, () => {
  const run = (args, extraEnv = {}) => spawnSync("bash", ["scripts/ci/linux-dev-packages.sh", ...args], {
    cwd: REPO,
    env: { ...process.env, ...extraEnv },
    encoding: "utf8",
    timeout: STUCK,
  });

  const dev = run(["--print-packages"]);
  assert.equal(dev.status, 0, dev.stderr);
  const devPkgs = dev.stdout.trim().split("\n");
  assert.ok(devPkgs.includes("libxcb1-dev"));
  assert.ok(devPkgs.includes("mold"));
  assert.ok(!devPkgs.includes("xvfb"));

  const runtime = run(["--print-packages", "--runtime"]);
  assert.equal(runtime.status, 0, runtime.stderr);
  const runtimePkgs = runtime.stdout.trim().split("\n");
  assert.ok(runtimePkgs.includes("libxcb1-dev"));
  assert.ok(runtimePkgs.includes("xvfb"));
  assert.ok(runtimePkgs.includes("mesa-vulkan-drivers"));
  assert.ok(runtimePkgs.includes("bubblewrap"));
  assert.ok(runtimePkgs.length > devPkgs.length);

  const noMold = run(["--print-packages"], { NEED_MOLD: "0" });
  assert.equal(noMold.status, 0, noMold.stderr);
  assert.ok(!noMold.stdout.trim().split("\n").includes("mold"));

  const bad = run(["--print-packages", "/tmp/unused"]);
  assert.equal(bad.status, 64);
});

test("linux-dev-packages composite action installs offline, propagates exit codes, and checks manifest before save_ready", { skip: process.platform === "win32" }, (t) => {
  const action = YAML.parse(readFileSync(join(REPO, ".github/actions/linux-dev-packages/action.yml"), "utf8"));
  const { steps } = action.runs;
  const apt = steps.find((step) => step.id === "apt");
  const cache = steps.find((step) => step.id === "apt-cache");
  const install = steps.find((step) => step.id === "install");
  const wait = steps.find((step) => step.id === "wait");

  assert.equal(apt.if, "inputs.wait_dir == ''");
  assert.equal(cache.if, "inputs.wait_dir == ''");
  assert.equal(cache.with.path, "~/.cache/ardia-dev-apt");
  assert.equal(cache.with.key, "${{ steps.apt.outputs.prefix }}${{ steps.apt.outputs.week }}");
  assert.equal(cache.with["restore-keys"], "${{ steps.apt.outputs.prefix }}");
  assert.equal(install.if, "inputs.wait_dir == ''");
  assert.equal(install.env.ARDIA_APT_OFFLINE, "1");
  assert.equal(install.env.ARDIA_APT_EATMYDATA, "1");
  assert.equal(install.env.ARDIA_APT_LISTS_MAX_DAYS, "7");
  assert.equal(
    install.env.ARDIA_APT_CACHE_READ_ONLY,
    "${{ inputs.save_cache != 'true' || steps.apt-cache.outputs.cache-hit == 'true' || github.event_name != 'push' || github.ref != 'refs/heads/main' }}",
  );
  assert.equal(
    install.env.ARDIA_APT_REFRESH_CACHE,
    "${{ inputs.save_cache == 'true' && steps.apt-cache.outputs.cache-hit != 'true' && github.event_name == 'push' && github.ref == 'refs/heads/main' }}",
  );
  assert.equal(wait.if, "inputs.wait_dir != ''");

  const dir = mkdtempSync(join(tmpdir(), "linux-dev-packages-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  mkdirSync(join(dir, "scripts/build/linux"), { recursive: true });
  writeFileSync(
    join(dir, "scripts/build/linux/apt-install.sh"),
    '#!/usr/bin/env bash\necho "cache=$ARDIA_APT_CACHE pkgs=$*"\nif [ "${WRITE_MANIFEST:-0}" = 1 ]; then mkdir -p "$ARDIA_APT_CACHE"; echo "abc  a.deb" > "$ARDIA_APT_CACHE/manifest"; fi\nif [ "${WRITE_PACKAGES:-0}" = 1 ]; then mkdir -p "$ARDIA_APT_CACHE"; printf "libxcb1-dev\\nxvfb\\n" > "$ARDIA_APT_CACHE/packages"; fi\nif [ -n "${WRITE_FETCHED:-}" ]; then mkdir -p "$ARDIA_APT_CACHE"; printf "%s\\n" "$WRITE_FETCHED" > "$ARDIA_APT_CACHE/lists-fetched"; fi\nexit "${APT_RC:-0}"\n',
    { mode: 0o755 },
  );

  const cases = [
    [0, "0", "0", "", "false"],
    [0, "1", "1", "", "false"],
    [0, "1", "1", "0", "false"],
    [0, "1", "0", "1798860000", "false"],
    [0, "1", "1", "1798860000", "true"],
    [42, "1", "1", "1798860000", undefined],
  ];
  for (const background of ["false", "true"]) {
    for (const [rc, writeManifest, writePackages, writeFetched, expectedSaveReady] of cases) {
      const home = mkdtempSync(join(dir, "home-"));
      const temp = mkdtempSync(join(dir, "tmp-"));
      const output = join(temp, "output");
      writeFileSync(output, "");
      const env = {
        ...process.env,
        HOME: home,
        RUNNER_TEMP: temp,
        GITHUB_OUTPUT: output,
        PACKAGES: "libxcb1-dev xvfb",
        BACKGROUND: background,
        APT_RC: String(rc),
        WRITE_MANIFEST: writeManifest,
        WRITE_PACKAGES: writePackages,
        WRITE_FETCHED: writeFetched,
      };
      const run = (script, extra = {}) => spawnSync("bash", ["-c", script], {
        cwd: dir,
        env: { ...env, ...extra },
        encoding: "utf8",
        timeout: STUCK,
      });

      const started = run(install.run);
      if (background === "false") {
        assert.equal(started.status, rc, started.stderr);
        assert.equal(started.stdout.trim(), `cache=${home}/.cache/ardia-dev-apt pkgs=libxcb1-dev xvfb`);
        continue;
      }
      assert.equal(started.status, 0, started.stderr);
      const { dir: waitDir } = parseOutput(output);
      assert.ok(waitDir, "background mode writes dir output");
      const waitOutput = join(temp, "wait-output");
      writeFileSync(waitOutput, "");
      const joined = run(wait.run, { DIR: waitDir, GITHUB_OUTPUT: waitOutput });
      assert.equal(joined.status, rc, joined.stderr);
      assert.equal(joined.stdout.trim(), `cache=${home}/.cache/ardia-dev-apt pkgs=libxcb1-dev xvfb`);
      assert.equal(parseOutput(waitOutput).save_ready, expectedSaveReady);
    }
  }
});

test("ci.yml overlaps cached Linux packages with rust-env and artifact download and saves only in trusted rust-build", () => {
  const ci = YAML.parse(readFileSync(join(REPO, ".github/workflows/ci.yml"), "utf8"));
  for (const jobName of ["rust-build", "rust-lint", "rust-tests"]) {
    const steps = ci.jobs[jobName].steps;
    const startIdx = steps.findIndex((step) => step.uses === "./.github/actions/linux-dev-packages" && step.with?.background === "true");
    const waitIdx = steps.findIndex((step) => step.uses === "./.github/actions/linux-dev-packages" && step.with?.wait_dir === "${{ steps.apt.outputs.dir }}");
    assert.ok(startIdx > 0, `${jobName} starts linux-dev-packages in background`);
    assert.ok(waitIdx > startIdx + 1, `${jobName} overlaps work between start and wait`);
    assert.equal(steps[startIdx].id, "apt", jobName);
    assert.equal(steps[startIdx].with.runtime, "true", jobName);

    const overlap = steps.slice(startIdx + 1, waitIdx).map((step) => step.uses?.split("@")[0]);
    if (jobName === "rust-tests") {
      assert.deepEqual(overlap, ["actions/setup-node", "actions/download-artifact"]);
      assert.equal(steps[startIdx].with.save_cache, undefined);
      assert.equal(steps.some((step) => step.uses?.startsWith("actions/cache/save@")), false);
    } else {
      assert.deepEqual(overlap, ["./.github/actions/rust-env"]);
      if (jobName === "rust-build") {
        assert.equal(steps[startIdx].with.save_cache, "true");
        const save = steps.find((step) => step.uses?.startsWith("actions/cache/save@"));
        assert.ok(save, "rust-build saves the weekly apt cache");
        assert.equal(save.if, "github.event_name == 'push' && github.ref == 'refs/heads/main' && steps.apt.outputs.cache_hit != 'true' && steps.apt-wait.outputs.save_ready == 'true'");
        assert.equal(save.with.path, "~/.cache/ardia-dev-apt");
        assert.equal(save.with.key, "${{ steps.apt.outputs.cache_key }}");
      } else {
        assert.equal(steps[startIdx].with.save_cache, undefined);
        assert.equal(steps.some((step) => step.uses?.startsWith("actions/cache/save@")), false);
      }
    }
  }
});
