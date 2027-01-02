import { expect, test } from "bun:test";
import { join } from "node:path";

const script = join(import.meta.dir, "../../scripts/update-cua-driver.ts");

test.each(["--version", "--summary-out", "--repo-root"])("the cua-driver updater says %s needs a value", (flag) => {
  for (const argv of [["--check", flag], [flag, "--check"]]) {
    const ran = Bun.spawnSync([process.execPath, script, ...argv], { stdout: "pipe", stderr: "pipe", timeout: 30_000 });
    expect(ran.stdout.toString()).toBe("");
    expect(ran.stderr.toString()).toBe(`${flag} needs a value\n`);
    expect(ran.exitCode).toBe(1);
  }
});
