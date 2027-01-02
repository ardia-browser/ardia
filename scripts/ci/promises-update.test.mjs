import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { testFolder } from "../lib/test-folder.mjs";
import { add, formatLock, LOCK } from "./promises.mjs";

test("--update refuses a second issue instead of leaving it out", () => {
  const root = testFolder("promises-update-");
  const ci = join(root, "scripts/ci");
  mkdirSync(ci, { recursive: true });
  for (const name of ["promises.mjs", "test-source.mjs"]) copyFileSync(fileURLToPath(new URL(name, import.meta.url)), join(ci, name));
  const source = (value) => `test("first", () => check(${value}));\ntest("second", () => check(${value}));\n`;
  writeFileSync(join(root, "a.test.mjs"), source(1));
  const before = formatLock(add(root, add(root, [], 7, "a.test.mjs", "first"), 12, "a.test.mjs", "second"));
  writeFileSync(join(root, LOCK), before);
  writeFileSync(join(root, "a.test.mjs"), source(2));
  const run = (...args) => spawnSync(process.execPath, [join(ci, "promises.mjs"), ...args], { encoding: "utf8" });

  const both = run("--update", "7", "12");
  assert.equal(both.status, 1, both.stdout);
  assert.match(both.stderr, /--update takes one issue number/);
  assert.equal(readFileSync(join(root, LOCK), "utf8"), before);

  for (const issue of ["7", "12"]) assert.equal(run("--update", issue).status, 0);
  assert.match(run().stdout, /2 promises hold/);
});
