import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, readFileSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { requirePackage } from "../lib/packages.cjs";
import { testFolder } from "../lib/test-folder.mjs";

const YAML = requirePackage("yaml");
const ACTION_URL = new URL("../../.github/actions/rust-cache-save/action.yml", import.meta.url);
const readAction = () => YAML.parse(readFileSync(ACTION_URL, "utf8"));
const bash = { skip: process.platform === "win32" && "drives bash scripts" };

const findGnuTar = () => {
  for (const bin of ["gtar", "tar"]) {
    const res = spawnSync(bin, ["--version"], { encoding: "utf8" });
    if (res.status === 0 && /GNU tar/.test(res.stdout)) return bin;
  }
  return null;
};

test("macOS and Linux Cargo cache saves enable long-distance zstd and restore default compression afterwards", bash, () => {
  const action = readAction();
  const { steps } = action.runs;
  const wrapIndex = steps.findIndex((step) => step.name === "Compress Cargo cache with fast long-distance zstd");
  const saveIndex = steps.findIndex((step) => step.uses?.startsWith("actions/cache/save@"));
  const restoreIndex = steps.findIndex((step) => step.name === "Restore default compression for subsequent caches");
  assert.ok(wrapIndex >= 0, "missing zstd wrapper step");
  assert.ok(saveIndex > wrapIndex, "wrapper must run before actions/cache/save");
  assert.ok(restoreIndex > saveIndex, "cleanup must run after actions/cache/save");

  const wrap = steps[wrapIndex];
  const restore = steps[restoreIndex];
  assert.equal(wrap.if, "(runner.os == 'macOS' || runner.os == 'Linux') && inputs.save == 'true'");
  assert.equal(restore.if, "always() && (runner.os == 'macOS' || runner.os == 'Linux') && inputs.save == 'true'");
  assert.doesNotMatch(wrap.run, /desktop-macos-v4-|gpui-macos-v4-/);
  assert.match(wrap.run, /command -v zstd/);
  assert.match(wrap.run, /zstd -T0 -1 --long=27 --zstd=ldmHashRateLog=12 "\$@"/);
  assert.match(wrap.run, /GITHUB_PATH/);
  assert.match(restore.run, /cargo-cache-zstd\/zstdmt/);

  const dir = testFolder("rust-cache-save-zstd-");
  const stubZstdDir = join(dir, "stub-zstd");
  const runnerTemp = join(dir, "runner-temp");
  const ghPath = join(dir, "github-path");
  mkdirSync(stubZstdDir, { recursive: true });
  mkdirSync(runnerTemp, { recursive: true });
  const stubZstd = join(stubZstdDir, "zstd");
  writeFileSync(stubZstd, "#!/bin/bash\nexit 0\n");
  chmodSync(stubZstd, 0o755);
  writeFileSync(ghPath, "");

  const wrapRes = spawnSync("/bin/bash", ["--norc", "-ec", wrap.run], {
    env: { ...process.env, PATH: `${stubZstdDir}:${process.env.PATH}`, RUNNER_TEMP: runnerTemp, GITHUB_PATH: ghPath },
    encoding: "utf8",
  });
  assert.equal(wrapRes.status, 0, wrapRes.stdout + wrapRes.stderr);

  const binDir = join(runnerTemp, "cargo-cache-zstd");
  const zstdmt = join(binDir, "zstdmt");
  assert.ok(existsSync(zstdmt));
  assert.ok((statSync(zstdmt).mode & 0o111) !== 0);
  assert.match(readFileSync(zstdmt, "utf8"), /exec zstd -T0 -1 --long=27 --zstd=ldmHashRateLog=12 "\$@"/);
  assert.equal(readFileSync(ghPath, "utf8").trim(), binDir);

  const hasZstd = spawnSync("zstd", ["--version"]).status === 0 && spawnSync("unzstd", ["--version"]).status === 0;
  if (hasZstd) {
    const src = join(dir, "src");
    const dst = join(dir, "dst");
    mkdirSync(join(src, "payload"), { recursive: true });
    mkdirSync(dst, { recursive: true });
    const content = Buffer.alloc(2 * 1024 * 1024, "ardia-cache-block-");
    writeFileSync(join(src, "payload", "unit.rlib"), content);
    const archive = join(dir, "cache.tzst");
    const gnuTar = findGnuTar();
    const envWithWrapper = { ...process.env, PATH: `${binDir}:${process.env.PATH}` };
    if (gnuTar) {
      const packRes = spawnSync(gnuTar, ["--posix", "-cf", archive, "-C", src, "payload", "--use-compress-program", "zstdmt"], {
        env: envWithWrapper,
        encoding: "utf8",
      });
      assert.equal(packRes.status, 0, packRes.stderr);
      const unpackRes = spawnSync(gnuTar, ["-xf", archive, "-C", dst, "--use-compress-program", "unzstd"], {
        encoding: "utf8",
      });
      assert.equal(unpackRes.status, 0, unpackRes.stderr);
    } else {
      const packRes = spawnSync("/bin/bash", ["--norc", "-euo", "pipefail", "-c", 'tar -cf - -C "$1" payload | "$2" > "$3"', "--", src, zstdmt, archive], {
        env: envWithWrapper,
        encoding: "utf8",
      });
      assert.equal(packRes.status, 0, packRes.stderr);
      const unpackRes = spawnSync("/bin/bash", ["--norc", "-euo", "pipefail", "-c", 'unzstd -c "$1" | tar -xf - -C "$2"', "--", archive, dst], {
        encoding: "utf8",
      });
      assert.equal(unpackRes.status, 0, unpackRes.stderr);
    }
    assert.deepEqual(readFileSync(join(dst, "payload", "unit.rlib")), content);
  }

  const restoreRes = spawnSync("/bin/bash", ["--norc", "-ec", restore.run], {
    env: { ...process.env, RUNNER_TEMP: runnerTemp },
    encoding: "utf8",
  });
  assert.equal(restoreRes.status, 0, restoreRes.stdout + restoreRes.stderr);
  assert.ok(!existsSync(zstdmt));
});

const denseLongDistance = (source) =>
  source.split("\n").filter((line) => /\bzstd\b.*\s-T\d+\b.*\s--long\b/.test(line) && !(Number(line.match(/\bldmHashRateLog=(\d+)/)?.[1]) >= 10));

test("multithreaded long-distance zstd samples its single-threaded match table sparsely, so a Cargo cache save isn't held to one core", () => {
  assert.deepEqual(denseLongDistance(readFileSync(ACTION_URL, "utf8")), []);
  for (const bad of ["exec zstd -T0 -1 --long=27", "zstd -T16 --long -3", "zstd -T0 --long=27 --zstd=ldmHashRateLog=7"]) assert.deepEqual(denseLongDistance(bad), [bad]);
  for (const good of ["zstd -T0 -3", "unzstd --long=27", "zstd -T0 --long=27 --zstd=ldmHashRateLog=12"]) assert.deepEqual(denseLongDistance(good), [], good);
});

test("wrapper step skips creating zstdmt when zstd is not on PATH", bash, () => {
  const wrap = readAction().runs.steps.find((step) => step.name === "Compress Cargo cache with fast long-distance zstd");
  assert.ok(wrap);
  const dir = testFolder("rust-cache-save-no-zstd-");
  const runnerTemp = join(dir, "runner-temp");
  const ghPath = join(dir, "github-path");
  mkdirSync(runnerTemp, { recursive: true });
  writeFileSync(ghPath, "");

  const res = spawnSync("/bin/bash", ["--norc", "-ec", wrap.run], {
    env: { PATH: "/nonexistent-bin", RUNNER_TEMP: runnerTemp, GITHUB_PATH: ghPath },
    encoding: "utf8",
  });
  assert.equal(res.status, 0, res.stdout + res.stderr);
  assert.ok(!existsSync(join(runnerTemp, "cargo-cache-zstd", "zstdmt")));
  assert.equal(readFileSync(ghPath, "utf8"), "");
});

test("macOS transient artifact pruning removes target-triple and release-macos build dSYMs while preserving symlinks and build outputs", bash, () => {
  const prune = readAction().runs.steps.find((step) => step.name === "Prune transient Cargo artifacts");
  assert.ok(prune);
  const dir = testFolder("rust-cache-save-dsym-");
  const stubBin = join(dir, "stub-bin");
  const external = join(dir, "external-dsym");
  const workspace = join(dir, "ws");
  mkdirSync(stubBin, { recursive: true });
  mkdirSync(external, { recursive: true });
  mkdirSync(workspace, { recursive: true });
  writeFileSync(join(external, "keep.txt"), "external");
  for (const name of ["python3", "git"]) {
    const stub = join(stubBin, name);
    writeFileSync(stub, "#!/bin/bash\nexit 0\n");
    chmodSync(stub, 0o755);
  }

  const drop = [
    "debug/build/a/out/a.dSYM/file",
    "aarch64-apple-darwin/debug/build/b/out/b.dSYM/file",
    "aarch64-apple-darwin/debug/build/b/sub/out/c.dSYM/file",
    "release-macos/build/d/out/d.dSYM/file",
    "release-macos/aarch64-apple-darwin/release/build/e/out/e.dSYM/file",
  ];
  const keep = [
    "aarch64-apple-darwin/debug/build/b/out/keep.o",
    "aarch64-apple-darwin/debug/.fingerprint/x/dep",
    "release-macos/aarch64-apple-darwin/release/build/e/out/keep.a",
  ];
  for (const rel of [...drop, ...keep]) {
    const file = join(workspace, "target", rel);
    mkdirSync(join(file, ".."), { recursive: true });
    writeFileSync(file, "data");
  }
  const linkParent = join(workspace, "target/debug/build/link/out");
  mkdirSync(linkParent, { recursive: true });
  const linkPath = join(linkParent, "link.dSYM");
  symlinkSync(external, linkPath);

  const res = spawnSync("/bin/bash", ["--norc", "-ec", prune.run], {
    cwd: workspace,
    env: { ...process.env, PATH: `${stubBin}:${process.env.PATH}`, RUNNER_OS: "macOS", METAL_STAMP: "", TIMES_FILE: "target/source-times.json", SCOPED_CRATES: "" },
    encoding: "utf8",
  });
  assert.equal(res.status, 0, res.stdout + res.stderr);
  for (const rel of drop) assert.ok(!existsSync(join(workspace, "target", rel)), `expected pruned: ${rel}`);
  for (const rel of keep) assert.ok(existsSync(join(workspace, "target", rel)), `expected kept: ${rel}`);
  assert.ok(existsSync(linkPath));
  assert.equal(readFileSync(join(external, "keep.txt"), "utf8"), "external");
});
