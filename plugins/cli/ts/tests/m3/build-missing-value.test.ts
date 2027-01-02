import { expect, test } from "bun:test";
import { join } from "node:path";

const script = join(import.meta.dir, "../../scripts/build.sh");

test.skipIf(process.platform === "win32").each(["--version", "--target", "--out", "--node-headers"])("build.sh says %s needs a value", (flag) => {
  const ran = Bun.spawnSync(["sh", script, flag], { stdout: "pipe", stderr: "pipe", timeout: 30_000 });
  expect(ran.stderr.toString()).toBe(`build.sh: ${flag} needs a value\n`);
  expect(ran.exitCode).toBe(64);
});
