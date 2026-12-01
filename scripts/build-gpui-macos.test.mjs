import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const bundler = join(root, "scripts/build-gpui-macos.sh");
const onMac = { skip: process.platform !== "darwin" && "the bundler packages a macOS app and runs only on a Mac" };

function dryRun(...extra) {
  const out = mkdtempSync(join(tmpdir(), "gpui-bundle-"));
  const result = spawnSync("bash", [bundler, "--dry-run", "--no-framework", "--skip-build", "--out", out, ...extra], {
    cwd: root,
    encoding: "utf8",
    env: { ...process.env, CARGO_TARGET_DIR: join(out, "target") },
  });
  assert.equal(result.status, 0, result.stderr);
  return result.stdout;
}

test("a release bundle compiles AppIcon.icon into its asset catalog, so the icon follows the Dark, Clear and Tinted styles", onMac, () => {
  const steps = dryRun("--brand", "release");
  assert.match(steps, /actool --compile .* --app-icon AppIcon .*Ardia-macOS\/AppIcon\.icon/);
  assert.doesNotMatch(steps, /Ardia\\? Dev/);
});

test("a dev bundle compiles the Debug icon instead and is named Ardia Dev", onMac, () => {
  const steps = dryRun();
  assert.match(steps, /actool --compile .* --app-icon AppIcon-Dev .*Ardia-macOS\/AppIcon-Dev\.icon/);
  assert.match(steps, /CFBundleDisplayName -string Ardia\\ Dev/);
});
