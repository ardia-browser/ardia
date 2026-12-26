import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { root } from "../lib/gpui-source.mjs";

const OLD_FILE = "scripts/gpui-invariants.test.mjs";
const FOLDER = "scripts/gpui-invariants";
const git = (...args) => {
  try {
    return execFileSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 26, stdio: ["ignore", "pipe", "ignore"] });
  } catch {
    return null;
  }
};
const titles = (source) => [...source.matchAll(/^test\(("(?:\\.|[^"\\])*")/gm)].map(([, title]) => title);
const added = (before, now) => titles(now).filter((title) => !titles(before).includes(title));

test("a new check gets its own file, so two pull requests never add theirs at the same spot", () => {
  const merge = process.env.GITHUB_EVENT_NAME === "pull_request" && git("rev-parse", "--verify", "HEAD^2") !== null;
  const base = (merge ? git("rev-parse", "HEAD^1") : git("merge-base", "HEAD", "origin/main"))?.trim();
  const knowsTheFolder = (commit) => git("cat-file", "-e", `${commit}:${FOLDER}`) !== null;
  if (!base || !knowsTheFolder(base) || !knowsTheFolder(merge ? "HEAD^2" : "HEAD")) return;
  const before = git("show", `${base}:${OLD_FILE}`);
  assert.ok(before, `${OLD_FILE} can't be read at ${base}`);
  const now = git("show", `HEAD:${OLD_FILE}`);
  assert.deepEqual(added(before, now), [], `move each new check to its own file in ${FOLDER}/, which runs by itself`);
});

test("the rule for new checks sees an added check and lets one leave", () => {
  const before = 'test("one", () => {\n});\ntest("a \\"quoted\\" two", () => {\n});\n';
  assert.deepEqual(added(before, `${before}test("three", () => {\n});\n`), ['"three"']);
  assert.deepEqual(added(before, 'test("one", () => {\n});\n'), []);
});
