import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";

const looksOnce = (source) => [...source.matchAll(/\bassert\w*\b[^\n]*\bprocess_table\(\)/g)].map(([line]) => line);

test("no Python test looks once in the process table for a process it had killed, which can still be exiting", () => {
  assert.equal(looksOnce("self.assertNotIn(child, {pid for pid, _, _ in gpui.process_table()})").length, 1);
  assert.equal(looksOnce("assert child not in dict(process_table())").length, 1);
  assert.equal(looksOnce('for pid, parent, _ in gpui.process_table():\nself.assertEqual(alive.read(), b"")').length, 0);
  const tests = execFileSync("git", ["ls-files", "*.test.py", "**/test_*.py"], { cwd: root, encoding: "utf8" }).split("\n").filter(Boolean);
  assert.ok(tests.includes("scripts/ci/test-runner.test.py"));
  assert.deepEqual(tests.flatMap((path) => looksOnce(read(path)).map((line) => `${path}: ${line}`)), [], "give the process a pipe and read it to its end, as WindowsArchiveTest.lifeline does");
});
