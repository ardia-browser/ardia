import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

const GUARDED = [
  "scripts/benchmarks/desktop/seed.mjs",
  "apps/phone/scripts/android-version.ts",
  "apps/phone/scripts/bundle-export.ts",
  "apps/phone/scripts/bundle-guard.ts",
  "apps/phone/scripts/phone-sync-relay.mjs",
  "engine/ardiacore-linux/tests/sync_reference.mjs",
  "scripts/lib/release-note.mjs",
  "scripts/benchmarks/desktop/gate-verdict.mjs",
  "scripts/benchmarks/desktop/bench-sweep.mjs",
  "scripts/release/preflight.mjs",
  "scripts/lint-pipefail-readers.mjs",
  "scripts/engine/upstream-pins.mjs",
  "scripts/lib/instance.mjs",
  "scripts/gpui-ux-invariants.mjs",
  "scripts/linux/smoke.mjs",
  "scripts/linux/smoke-gpui.mjs",
  "scripts/linux/ubo-seed.mjs",
  "scripts/linux/sign-update.mjs",
  "scripts/windows/sign-update.mjs",
  "apps/browser/scripts/command-tables.mjs",
  "apps/phone/scripts/glass-plate-check.mjs",
  "scripts/ci/parity-tests.mjs",
  "scripts/ci/promises.mjs",
  "scripts/ci/cache-trust.mjs",
  "scripts/ci/prune-caches.mjs",
  "scripts/lib/worktree-deps.mjs",
];

const EXISTS = /\bexistsSync\(process\.argv\[1\]\)/;
const RESOLVES = /\brealpathSync\(process\.argv\[1\]\)/;

const guardLine = (file) => readFileSync(join(root, file), "utf8").split("\n").find((line) => /^if \(.*process\.argv\[1\]/.test(line)) ?? "";

test("every main-module guard checks that argv[1] exists before resolving it, and resolves it before comparing", () => {
  for (const file of GUARDED) {
    const line = guardLine(file);
    const exists = line.search(EXISTS);
    const resolves = line.search(RESOLVES);
    assert.ok(exists > 0 && resolves > exists, `${file}: ${line}`);
  }
});

test("no script compares argv[1] with its own module without resolving symlinks, or resolves argv[1] before checking it exists", () => {
  const files = execFileSync("git", ["-C", root, "ls-files", "-z", "*.mjs", "*.js", "*.cjs", "*.ts", "*.mts"], { encoding: "utf8" }).split("\0").filter(Boolean);
  const problems = files.flatMap((file) => {
    let text;
    try {
      text = readFileSync(join(root, file), "utf8");
    } catch {
      return [];
    }
    if (!text.includes("process.argv[1]")) return [];
    return text.split("\n").flatMap((line, i) => {
      if (!line.includes("process.argv[1]")) return [];
      const where = `${file}:${i + 1}: ${line.trim()}`;
      const resolves = line.search(RESOLVES);
      if (line.includes("import.meta.url") && resolves < 0) return [`unresolved: ${where}`];
      if (resolves >= 0 && !(line.search(EXISTS) >= 0 && line.search(EXISTS) < resolves)) return [`resolved before checking it exists: ${where}`];
      return [];
    });
  });
  assert.deepEqual(problems, []);
});

test("a script run through a symlinked path still runs its main", () => {
  const dir = mkdtempSync(join(realpathSync(tmpdir()), "entry-guards-"));
  try {
    for (const file of ["scripts/benchmarks/desktop/gate-verdict.mjs", "scripts/benchmarks/desktop/bench-sweep.mjs"]) {
      const link = join(dir, basename(file));
      symlinkSync(join(root, file), link);
      const run = spawnSync(process.execPath, [link], { encoding: "utf8", input: "", timeout: 30_000 });
      assert.notEqual(run.status, 0, `${file} exited 0 through ${link}: its main never ran`);
      assert.match(run.stdout + run.stderr, new RegExp(`node scripts/benchmarks/desktop/${basename(file).replace(".", "\\.")}`), file);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("importing a script while the process's first argument is a path that doesn't exist neither throws nor runs its main", async (t) => {
  const missing = join(root, "no-such-dir-for-entry-guards");
  for (const file of GUARDED) {
    await t.test(file, (st) => {
      const run = spawnSync(process.execPath, ["--no-warnings", "--input-type=module", "-e", `await import(${JSON.stringify(join(root, file))}); console.log("imported");`, missing], { encoding: "utf8", timeout: 30_000 });
      const absentPackage = run.stderr.match(/ERR_MODULE_NOT_FOUND[^\n]*Cannot find package '([^']+)'/);
      if (run.status !== 0 && absentPackage) return st.skip(`${absentPackage[1]} isn't installed, so the import can't reach the guard`);
      assert.equal(run.status, 0, run.stderr.slice(0, 600));
      assert.match(run.stdout, /^imported\s*$/);
    });
  }
});
