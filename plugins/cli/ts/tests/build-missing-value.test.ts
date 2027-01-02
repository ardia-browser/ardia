import { describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import path from "node:path";

const TS_DIR = path.resolve(import.meta.dir, "..");
const CLI_DIR = path.resolve(TS_DIR, "..");
const TS_BUILD = path.join(TS_DIR, "scripts", "build.sh");
const PACK_BUILD = path.join(CLI_DIR, "scripts", "build.sh");
const INSTALL_SH = path.join(CLI_DIR, "install.sh");
const VALUE_FLAGS = ["--version", "--target", "--out", "--node-headers"];

describe("plugins/cli/ts/scripts/build.sh missing option values", () => {
  test.skipIf(process.platform === "win32").each(VALUE_FLAGS)(
    "build.sh says %s needs a value when passed alone",
    (flag) => {
      const ran = spawnSync("sh", [TS_BUILD, flag], { encoding: "utf8", timeout: 15_000 });
      expect(ran.status).toBe(64);
      expect(ran.stdout).toBe("");
      expect(ran.stderr).toBe(`build.sh: ${flag} needs a value\n`);
    },
  );

  test.skipIf(process.platform === "win32").each(VALUE_FLAGS)(
    "build.sh says %s needs a value when trailing after earlier options",
    (flag) => {
      const prior = flag === "--version" ? ["--bun-only"] : ["--version", "1.2.3", "--bun-only"];
      const ran = spawnSync("sh", [TS_BUILD, ...prior, flag], { encoding: "utf8", timeout: 15_000 });
      expect(ran.status).toBe(64);
      expect(ran.stdout).toBe("");
      expect(ran.stderr).toBe(`build.sh: ${flag} needs a value\n`);
    },
  );
});

describe("sibling CLI shell option parsers reject missing values cleanly", () => {
  test.skipIf(process.platform === "win32").each(["--platform", "--from"])(
    "plugins/cli/scripts/build.sh rejects trailing %s with exit 64",
    (flag) => {
      const ran = spawnSync("sh", [PACK_BUILD, "1.2.3", "/tmp/ardia-missing-val-unused", flag], {
        encoding: "utf8",
        timeout: 15_000,
      });
      expect(ran.status).toBe(64);
      expect(ran.stdout).toBe("");
      expect(ran.stderr).toContain("plugins/cli/scripts/build.sh");
    },
  );

  test.skipIf(process.platform === "win32").each(["--version", "--sha256"])(
    "plugins/cli/install.sh says %s needs a value",
    (flag) => {
      const ran = spawnSync("sh", [INSTALL_SH, flag], { encoding: "utf8", timeout: 15_000 });
      expect(ran.status).toBe(1);
      expect(ran.stdout).toBe(`error ${flag} needs a value\n`);
      expect(ran.stderr).toBe("");
    },
  );
});
