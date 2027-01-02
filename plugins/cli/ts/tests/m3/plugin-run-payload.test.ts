import "../libc-loaded.ts";
import { describe, expect, test } from "bun:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { saveRegistry } from "../../src/browse/auth/providers.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { localAnswer } from "../../src/browse/local-answer.ts";
import { runLocal } from "../../src/browse/local.ts";
import { browseDir, closeFd } from "../../src/browse/paths.ts";
import { dumps, type JsonObject, type Value } from "../../src/json.ts";

const BAD_PAYLOADS = [
  "",
  "   ",
  "{bad",
  "hello",
  "{'a': 1}",
  '{"a": 1} x',
  "[1,]",
  "\ufeff{}",
  "1".repeat(5000),
  "[".repeat(10000) + "]".repeat(10000),
];

function echoPluginRoot(): string {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "ardia-plugin-payload-")));
  const binDir = path.join(root, "bin");
  fs.mkdirSync(binDir);
  const command = path.join(binDir, "echo-plugin");
  fs.writeFileSync(
    command,
    "#!/bin/sh\nbody=$(cat)\nprintf '{\"protocol\":\"agent-browser.plugin.v1\",\"success\":true,\"data\":%s}\\n' \"$body\"\n",
    { mode: 0o700 },
  );
  closeFd(browseDir(root));
  saveRegistry(root, [{ name: "demo", package: "demo", version: "1.0.0", spec: "demo@1.0.0", command, capabilities: ["lookup"] }]);
  return root;
}

describe("plugin run --payload", () => {
  test("says when --payload isn't valid JSON for separate and inline flags", async () => {
    for (const payload of BAD_PAYLOADS) {
      for (const flagArgs of [["--payload", payload], [`--payload=${payload}`]]) {
        const error = await runLocal("plugin", ["run", "demo", "lookup", ...flagArgs], os.tmpdir(), {}, os.tmpdir()).catch((caught: unknown) => caught);
        expect(error).toBeInstanceOf(Usage);
        const message = (error as Usage).message;
        expect(message).toStartWith("--payload isn't valid JSON (");
        expect(message).toEndWith(")");
        expect(message).not.toContain("\n");
      }
    }
  });

  test("rejects missing --payload value and missing positional args", async () => {
    const missingValue = await runLocal("plugin", ["run", "demo", "lookup", "--payload"], os.tmpdir(), {}, os.tmpdir()).catch((caught: unknown) => caught);
    expect(missingValue).toBeInstanceOf(Usage);
    expect((missingValue as Usage).message).toBe("--payload needs a value");

    const missingArgs = await runLocal("plugin", ["run", "demo"], os.tmpdir(), {}, os.tmpdir()).catch((caught: unknown) => caught);
    expect(missingArgs).toBeInstanceOf(Usage);
    expect((missingArgs as Usage).message).toBe("Usage: ardia browse plugin run <name> <type> [--payload json]");
  });

  test("renders bad --payload as one line in plain mode and structured JSON in --json mode", async () => {
    const plain = await localAnswer(() => runLocal("plugin", ["run", "demo", "lookup", "--payload", "{bad"], os.tmpdir(), {}, os.tmpdir()), {});
    expect(plain).toBeDefined();
    expect(plain?.get("exit")).toBe(1n);
    expect(plain?.get("out")).toBe("");
    const plainErr = plain?.get("err") as string;
    expect(plainErr.trimEnd().split("\n")).toHaveLength(1);
    expect(plainErr).toStartWith("✗ --payload isn't valid JSON (");
    expect(plainErr).toContain("Expecting property name enclosed in double quotes");

    const asJson = await localAnswer(() => runLocal("plugin", ["run", "demo", "lookup", "--payload", "{bad"], os.tmpdir(), { json: true }, os.tmpdir()), { json: true });
    expect(asJson).toBeDefined();
    expect(asJson?.get("exit")).toBe(1n);
    expect(asJson?.get("err")).toBe("");
    const decoded = JSON.parse(asJson?.get("out") as string) as { success: unknown; data: unknown; error: unknown };
    expect(decoded.success).toBe(false);
    expect(decoded.data).toBeNull();
    expect(typeof decoded.error).toBe("string");
    expect(decoded.error as string).toMatch(/^--payload isn't valid JSON \(/);
    expect(decoded.error as string).toContain("Expecting property name enclosed in double quotes");
  });

  test("passes omitted, object, array, and falsy JSON payloads faithfully", async () => {
    const root = echoPluginRoot();
    try {
      const cases: Array<[string[], string]> = [
        [[], "{}"],
        [["--payload", '{"a": 1, "ok": true}'], '{"a":1,"ok":true}'],
        [['--payload=[1, "two", null]'], '[1,"two",null]'],
        [["--payload", "0"], "0"],
        [["--payload", "false"], "false"],
      ];
      for (const [flagArgs, expected] of cases) {
        const result = await runLocal("plugin", ["run", "demo", "lookup", ...flagArgs], root, {}, root);
        expect(result).not.toBeNull();
        const data = result?.data as JsonObject;
        expect(dumps(data.get("request") as Value, "compact")).toBe(expected);
      }
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
});
