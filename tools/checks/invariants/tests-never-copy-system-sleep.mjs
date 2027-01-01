import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { maskLiterals, read, root, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const SKIP_DIRS = new Set(["node_modules", "target"]);
const allRustFiles = (dir) =>
  readdirSync(join(root, dir), { withFileTypes: true }).flatMap((entry) => {
    const path = `${dir}/${entry.name}`;
    if (entry.isDirectory()) return SKIP_DIRS.has(entry.name) ? [] : allRustFiles(path);
    return entry.isFile() && entry.name.endsWith(".rs") ? [path] : [];
  }).sort();

const SLEEP_LITERAL = /"\/(?:usr\/)?bin\/sleep"/;
const DIRECT_SLEEP_RUN = /\bCommand::new\(\s*"\/(?:usr\/)?bin\/sleep"\s*\)/g;
const DIRECT_SLEEP_COPY = /\b(?:std::fs::copy|fs::copy|copy_as)\s*\([^;]*?"\/(?:usr\/)?bin\/sleep"|\bCommand::new\(\s*"cp"\s*\)[^;]*?"\/(?:usr\/)?bin\/sleep"|\b(?:shell\s*\(|Command::new\(\s*"sh"\s*\))[^;]*?\bcp\b[^;]*?"\/(?:usr\/)?bin\/sleep"/gs;
const FN_DEF = /\bfn\s+(\w+)\s*(?:<[^>{;]*>)?\s*\([^)]*\)[^{;]*\{/g;
const CONST_OR_STATIC = /\b(?:const|static)\s+(?:mut\s+)?(\w+)\b[^;]*?;/gs;
const COPY_SITE = /\b(?:std::fs::copy|fs::copy|copy_as)\s*\(|\bCommand::new\(\s*"cp"\s*\)|\bshell\s*\([^;]*?\bcp\b/s;

function blockEnd(text, open) {
  let depth = 0;
  for (let at = open; at < text.length; at++) {
    if (text[at] === "{") depth++;
    else if (text[at] === "}" && --depth === 0) return at;
  }
  return text.length;
}

const lineAt = (text, index) => text.slice(0, index).split("\n").length;

function copiesSystemSleep(source) {
  const stripped = withoutComments(source).replace(DIRECT_SLEEP_RUN, (m) => m.replace(/[^\n]/g, " "));
  const masked = maskLiterals(stripped);
  const hits = new Set([...stripped.matchAll(DIRECT_SLEEP_COPY)].map((match) => lineAt(stripped, match.index)));
  const fns = [...masked.matchAll(FN_DEF)].map((match) => {
    const open = match.index + match[0].length - 1;
    return { name: match[1], line: lineAt(stripped, match.index), body: stripped.slice(open, blockEnd(masked, open) + 1) };
  });
  const helpers = new Set(fns.filter(({ body }) => SLEEP_LITERAL.test(body)).map(({ name }) => name));
  const bindings = new Set();
  for (const match of masked.matchAll(CONST_OR_STATIC)) {
    if (SLEEP_LITERAL.test(stripped.slice(match.index, match.index + match[0].length))) bindings.add(match[1]);
  }
  const callsHelper = helpers.size ? new RegExp(`\\b(?:${[...helpers].join("|")})\\s*\\(`) : null;
  const usesBinding = bindings.size ? new RegExp(`\\b(?:${[...bindings].join("|")})\\b`) : null;
  for (const { line, body } of fns) {
    if (COPY_SITE.test(body) && (SLEEP_LITERAL.test(body) || callsHelper?.test(body) || usesBinding?.test(body))) hits.add(line);
  }
  return [...hits].sort((a, b) => a - b);
}

const coreutilsInShells = (source) =>
  /"coreutils"/.test(withoutComments(source).match(/\b(?:pub(?:\([^)]*\))?\s+)?const\s+SHELLS\s*:\s*&\[&str\]\s*=\s*&\[([\s\S]*?)\];/)?.[1] ?? "");

test("system sleep copy detector catches direct and helper-routed copies without rejecting direct runs", () => {
  for (const sample of [
    'Command::new("cp").args(["/bin/sleep", dst]).status().unwrap();',
    'std::fs::copy("/usr/bin/sleep", &dst).unwrap();',
    'copy_as("/bin/sleep", dir, "agent");',
    'fn system_sleep() -> &\'static str { ["/usr/bin/sleep", "/bin/sleep"][0] }\nfn install(d: &Path) { copy_as(system_sleep(), d, "agent"); }',
    'fn t() { let source = "/bin/sleep"; std::fs::copy(source, dst).unwrap(); }',
    'const S: &str = "/usr/bin/sleep"; fn t() { let p = S; std::fs::copy(p, dst).unwrap(); }',
  ]) assert.ok(copiesSystemSleep(sample).length > 0, sample);
  for (const sample of [
    'Command::new("/bin/sleep").arg("30").spawn().unwrap();',
    '("/bin/sleep", false)',
    'assert!(!acts_for_others("/usr/bin/sleep"));',
    'crate::test_programs::install_as(&dir, "agent");',
    'fn table() { let _ = ("/bin/sleep", false); }\nfn copier() { std::fs::copy(a, b).unwrap(); }',
  ]) assert.deepEqual(copiesSystemSleep(sample), [], sample);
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
