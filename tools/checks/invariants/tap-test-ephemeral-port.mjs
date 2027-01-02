import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { read, root, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const TAP_SERVER = "plugins/cli/ts/tests/m3/tap.ts";
const TAP_TEST = "plugins/cli/ts/tests/m3/tap.test.ts";

const tapServerIssues = (source) => {
  const code = withoutComments(source, TAP_SERVER);
  const issues = [];
  if (/\bif\s*\([^)]*!\s*listen\b/.test(code)) issues.push("rejects --listen 0 with !listen");
  if (/ws:\/\/127\.0\.0\.1:\$\{listen\}\//.test(code)) issues.push("browserUrl uses raw listen instead of bound port");
  if (/record\(\{\s*k:\s*"meta"[^}]*\blisten\s*,/.test(code)) issues.push("meta record uses raw listen instead of bound port");
  return issues;
};

const tapTestIssues = (source, path) => {
  const code = withoutComments(source, path);
  const issues = [];
  if (/\b(?:PORT_BASE|TAP_PORT)\b/.test(code)) issues.push(`${path}: uses fixed PORT_BASE or TAP_PORT`);
  if (/"--listen"\s*,(?!\s*"0"\s*[,\]])/.test(code)) issues.push(`${path}: spawns tap.ts without --listen 0`);
  if (/\bafterEach\s*\(\s*(?!async\b)/.test(code)) issues.push(`${path}: synchronous afterEach cannot await tap.exited`);
  if (!/\.exited\b/.test(code)) issues.push(`${path}: never awaits tap.exited`);
  if (/await\s+reader\.read\(\)\s*;\s*reader\.releaseLock\(\)/.test(code)) issues.push(`${path}: reads stdout only once before releasing lock`);
  return issues;
};

test("tap.ts supports --listen 0 and tap unit tests use ephemeral ports with awaited teardown (#20811)", () => {
  assert.deepEqual(tapServerIssues(read(TAP_SERVER)), []);
  const tests = execFileSync("git", ["-C", root, "ls-files", "-z", "--", "plugins/cli/ts/tests/*.test.ts"], { encoding: "utf8" })
    .split("\0")
    .filter((path) => path && existsSync(join(root, path)) && /\btap\.ts\b/.test(read(path)));
  assert.ok(tests.includes(TAP_TEST), TAP_TEST);
  assert.deepEqual(tests.flatMap((path) => tapTestIssues(read(path), path)), []);
});

test("the tap ephemeral-port check rejects fixed ports, unawaited teardown, and single-chunk reads", () => {
  assert.deepEqual(tapServerIssues("if (!listen || !out) {}"), ["rejects --listen 0 with !listen"]);
  assert.deepEqual(tapServerIssues("return `ws://127.0.0.1:${listen}/devtools/browser/tap`;"), ["browserUrl uses raw listen instead of bound port"]);
  assert.deepEqual(tapServerIssues('record({ k: "meta", scratch: "", listen, mode: "live" });'), ["meta record uses raw listen instead of bound port"]);
  assert.deepEqual(
    tapServerIssues('if (!Number.isInteger(listen) || listen < 0 || !out) {}\nreturn `ws://127.0.0.1:${boundPort}/devtools/browser/tap`;\nrecord({ k: "meta", scratch: "", listen: boundPort, mode: "live" });'),
    [],
  );

  const badTest = [
    "const TAP_PORT = PORT_BASE + 18;",
    "afterEach(() => { tap.kill(); });",
    'spawn([process.execPath, TAP, "--listen", String(TAP_PORT)]);',
    "const first = await reader.read(); reader.releaseLock();",
  ].join("\n");
  assert.equal(tapTestIssues(badTest, "sample.test.ts").length, 5);

  const goodTest = [
    "afterEach(async () => { await tap.exited; });",
    'spawn([process.execPath, TAP, "--listen", "0"]);',
    "while (true) { const { done, value } = await reader.read(); if (done) break; }",
  ].join("\n");
  assert.deepEqual(tapTestIssues(goodTest, "sample.test.ts"), []);
});
