import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { read, root, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const SKIP_DIRS = new Set(["node_modules", "target"]);

function allRustFiles(dir) {
  return readdirSync(join(root, dir), { withFileTypes: true })
    .flatMap((entry) => {
      const path = `${dir}/${entry.name}`;
      if (entry.isDirectory()) return SKIP_DIRS.has(entry.name) ? [] : allRustFiles(path);
      return entry.isFile() && entry.name.endsWith(".rs") ? [path] : [];
    })
    .sort();
}

const SLEEP_LITERAL = /"\/(?:usr\/)?bin\/sleep"/;
const DIRECT_SLEEP_COPY = /\b(?:std::fs::copy|fs::copy|copy_as)\s*\([^;]*?"\/(?:usr\/)?bin\/sleep"|\bCommand::new\(\s*"cp"\s*\)[^;]*?"\/(?:usr\/)?bin\/sleep"|\b(?:shell\s*\(|Command::new\(\s*"sh"\s*\))[^;]*?\bcp\b[^;]*?"\/(?:usr\/)?bin\/sleep"/gs;
const HELPER_FN = /\bfn\s+(\w+)\s*\([^)]*\)[^{;]*\{/g;
const COPY_SITE = /\b(?:std::fs::copy|fs::copy|copy_as)\s*\([^;]*?|\bCommand::new\(\s*"cp"\s*\)[^;]*?|\bshell\s*\([^;]*?\bcp\b[^;]*?/s;

function blockEnd(text, open) {
  let depth = 0;
  for (let at = open; at < text.length; at++) {
    if (text[at] === "{") depth++;
    else if (text[at] === "}" && --depth === 0) return at;
  }
  return text.length;
}

function copiesSystemSleep(source) {
  const code = withoutComments(source);
  const hits = [...code.matchAll(DIRECT_SLEEP_COPY)].map((match) => code.slice(0, match.index).split("\n").length);
  const helpers = new Set();
  for (const match of code.matchAll(HELPER_FN)) {
    const body = code.slice(match.index + match[0].length - 1, blockEnd(code, match.index + match[0].length - 1) + 1);
    if (SLEEP_LITERAL.test(body) && !/Command::new\(\s*"\/(?:usr\/)?bin\/sleep"\s*\)/.test(body)) {
      helpers.add(match[1]);
    }
  }
  if (helpers.size > 0) {
    const names = [...helpers].join("|");
    const callsHelper = new RegExp(`\\b(?:${names})\\s*\\(`);
    for (const site of code.split(";")) {
      if (COPY_SITE.test(site) && callsHelper.test(site)) {
        hits.push(code.slice(0, code.indexOf(site)).split("\n").length);
      }
    }
  }
  return hits;
}

function coreutilsInShells(source) {
  const code = withoutComments(source);
  const block = code.match(/\b(?:pub(?:\([^)]*\))?\s+)?const\s+SHELLS\s*:\s*&\[&str\]\s*=\s*&\[([\s\S]*?)\];/);
  if (!block) return false;
  return /"coreutils"/.test(block[1]);
}

test("system sleep copy detector catches direct and helper-routed copies without rejecting direct runs", () => {
  const bad = [
    'Command::new("cp").args(["/bin/sleep", dst]).status().unwrap();',
    'std::fs::copy("/usr/bin/sleep", &dst).unwrap();',
    'copy_as("/bin/sleep", dir, "agent");',
    'fn system_sleep() -> &\'static str { ["/usr/bin/sleep", "/bin/sleep"][0] }\nfn install(d: &Path) { copy_as(system_sleep(), d, "agent"); }',
  ];
  for (const sample of bad) {
    assert.ok(copiesSystemSleep(sample).length > 0, sample);
  }
  const good = [
    'Command::new("/bin/sleep").arg("30").spawn().unwrap();',
    '("/bin/sleep", false)',
    'assert!(!acts_for_others("/usr/bin/sleep"));',
    'crate::test_programs::install_as(&dir, "agent");',
  ];
  for (const sample of good) {
    assert.deepEqual(copiesSystemSleep(sample), [], sample);
  }
  assert.equal(coreutilsInShells('const SHELLS: &[&str] = &["sh", "coreutils", "env"];'), true);
  assert.equal(coreutilsInShells('const SHELLS: &[&str] = &["sh", "env"];'), false);
});

test("no Rust crate copies system sleep and control_peer treats coreutils as a runner", () => {
  const scanned = allRustFiles("crates");
  assert.ok(scanned.includes("crates/app/src/control_peer/tests/linux.rs"));
  assert.ok(scanned.includes("crates/app/src/adopt/tests.rs"));
  const found = scanned.flatMap((path) => copiesSystemSleep(read(path)).map((line) => `${path}:${line}`));
  assert.deepEqual(found, [], "use crate::test_programs::install_as instead of copying system sleep");
  assert.equal(coreutilsInShells(read("crates/app/src/control_peer/runners.rs")), true);
  assert.match(read("crates/app/src/control_peer/tests/linux.rs"), /test_programs::install_as/);
  assert.match(read("crates/app/src/adopt/tests.rs"), /test_programs::install_as/);
});
