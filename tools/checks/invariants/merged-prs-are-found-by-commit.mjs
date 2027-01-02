import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";

const readsSubjects = (source) => /%(?:s|B)\b/.test(source) && /\bgit\b[^\n]*\blog\b/.test(source);
const findsPulls = (source) => /Merge pull request #|\\\(#\(?(?:\\d|\[0-9\])|\(#\$\{/.test(source);
const asksGitHub = (source) => /\bmerge_commit_sha\b|\bmergeCommit\b/.test(source);
const guesses = (source) => readsSubjects(source) && findsPulls(source) && !asksGitHub(source);

test("a script that looks for merged PRs in commit subjects also asks GitHub for their commits, since a rebased PR leaves no number there (#21267)", () => {
  const subjects = 'local("git", "log", "--format=%s", main)';
  assert.ok(guesses(`${subjects}.includes(\`(#\${number})\`)`));
  assert.ok(guesses(`${subjects}.matchAll(/\\(#(\\d+)\\)$/gm)`));
  assert.ok(guesses("git log --format='%h %s' | grep -oE '\\(#[0-9]+\\)'"));
  assert.ok(!guesses(`${subjects}.includes(\`(#\${number})\`) || onMain.has(pull.merge_commit_sha)`));
  assert.ok(!guesses(subjects));
  const scripts = ["scripts", ".github", "tools"].flatMap((folder) => files(folder, (path) => !/\.(?:md|json|td)$|\.test\.|\/fixtures\//.test(path)));
  const own = "tools/checks/invariants/merged-prs-are-found-by-commit.mjs";
  assert.ok(scripts.includes("scripts/release/nightly.mjs") && findsPulls(read("scripts/release/nightly.mjs")));
  assert.deepEqual(scripts.filter((path) => path !== own && guesses(read(path))), []);
});
