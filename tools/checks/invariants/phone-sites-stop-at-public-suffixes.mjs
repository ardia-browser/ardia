import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { read, root, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const LIST = "public_suffix_list.dat";
const SITES = /\bSiteStore\.normalize\(|\b(?:trusted|exempt)Hosts\b|\bprivateExemptions\b/;
const SUBDOMAINS = /hasSuffix\(\s*"\."\s*\+|hasSuffix\(\s*"\.\\\(|endsWith\(\s*"\.\$|endsWith\(\s*"\."\s*\+|substringAfter\(\s*(?:'\.'|"\.")|indexOf\(\s*(?:'\.'|"\.")|\bpageSuffixHashes\b|\bsuffixHashes\b/;
const ASKS = /(?:\bPublicSuffixes\.shared|[sS]uffixes\(\))\.(?:contains|isSuffix)\(|\bpageIsPartOf\(/;
const READERS = { "apps/ios/ArdiaUI/Sources/ArdiaShell/Core/PublicSuffixes.swift": "ruleCount", "mobile/shared/android/src/main/java/com/ardia/blocking/PublicSuffixes.kt": "RULE_COUNT" };
const HIDES_FAILURE = /\btry\?|\?\?\s*""|\.orEmpty\(\)|\?\.(?:bufferedReader|reader|use|useLines|readText)\b|\brunCatching\s*\{[^}]*\b(?:parse|read\w*|useLines)\(/;
const READS_LAST_RULE_WHOLE = /(?:&&|,|\bguard)\s*text\.hasSuffix\("\\n"\)\s*(?:,|else)|\bif \(!text\.endsWith\('\\n'\)\) throw\b/;
const unchecked = (code) => SITES.test(code) && SUBDOMAINS.test(code) && !ASKS.test(code);

test("a site chosen on a phone covers its subdomains only after the public suffix list is asked, so www.com never stands for .com (#21292)", () => {
  const files = execFileSync("git", ["-C", root, "ls-files", "-z", "--", "apps/ios/*.swift", "apps/android/*.kt", "mobile/shared/android/*.kt"], { encoding: "utf8" })
    .split("\0")
    .filter((path) => path && !/\/(?:Tests|test|androidTest)\//.test(path));
  const code = files.map((path) => [path, withoutComments(read(path), path)]);
  assert.ok(code.filter(([, text]) => SITES.test(text) && SUBDOMAINS.test(text)).length >= 2, "the site checks moved: point this rule at them");
  assert.deepEqual(code.filter(([, text]) => unchecked(text)).map(([path]) => path), [], "ask PublicSuffixes before a stored site covers a subdomain");
});

test("both phones read the same public suffix list", () => {
  const ios = read(`apps/ios/ArdiaUI/Sources/ArdiaShell/Resources/${LIST}`);
  assert.ok(ios === read(`mobile/shared/android/src/main/resources/com/ardia/blocking/${LIST}`), `copy Android's ${LIST} over the iPhone's`);
});

test("a phone that can't read the whole public suffix list says so instead of using an empty one (#21314)", () => {
  const list = read(`apps/ios/ArdiaUI/Sources/ArdiaShell/Resources/${LIST}`);
  assert.ok(list.endsWith("\n"), `end ${LIST} with a newline: without one, both phones take it for a cut list`);
  const rules = list.split("\n").filter((line) => line.trim() && !line.startsWith("//")).length;
  for (const [path, name] of Object.entries(READERS)) {
    const code = withoutComments(read(path), path);
    assert.ok(!HIDES_FAILURE.test(code), `${path} hides that the list can't be read`);
    assert.match(code, READS_LAST_RULE_WHOLE, `${path} must refuse a list that doesn't end with a newline: cut inside its last rule, it still has every rule (#21354)`);
    assert.equal(Number(code.match(new RegExp(`\\b${name} = ([\\d_]+)`))?.[1].replaceAll("_", "")), rules, `set ${name} in ${path} to the number of rules in ${LIST}`);
  }
  assert.ok(HIDES_FAILURE.test('let text = list.flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""'));
  assert.ok(HIDES_FAILURE.test("stream?.bufferedReader(Charsets.UTF_8)?.useLines { lines ->"));
  assert.ok(!READS_LAST_RULE_WHOLE.test("guard lines.count == Self.ruleCount else { throw CocoaError(.fileReadCorruptFile) }"));
  assert.ok(!READS_LAST_RULE_WHOLE.test('if (count != RULE_COUNT) throw EOFException("$count of $RULE_COUNT rules")'));
});

test("every phone source that opens the public suffix list is held to these rules", () => {
  const sources = execFileSync("git", ["-C", root, "ls-files", "-z", "--", "apps/ios/*.swift", "apps/android/*.kt", "mobile/shared/android/*.kt"], { encoding: "utf8" })
    .split("\0")
    .filter((path) => path && !/\/(?:Tests|test|androidTest)\//.test(path) && read(path).includes("public_suffix_list"));
  assert.deepEqual(sources.sort(), Object.keys(READERS).sort(), "add the new reader to READERS");
});

test("the desktop password plugin refuses to build its rules from a cut public suffix list (#21354)", () => {
  const folder = mkdtempSync(join(tmpdir(), "psl-"));
  try {
    for (const name of ["scripts", "src"]) mkdirSync(join(folder, name));
    const script = join(folder, "scripts/psl.mjs");
    copyFileSync(join(root, "plugins/cloud-vault/scripts/psl.mjs"), script);
    const list = "// ===BEGIN ICANN DOMAINS===\ncom\n// ===END ICANN DOMAINS===\n// ===BEGIN PRIVATE DOMAINS===\nzabc.net\n// ===END PRIVATE DOMAINS===\n";
    const build = (text) => {
      writeFileSync(join(folder, LIST), text);
      return spawnSync(process.execPath, [script, join(folder, LIST)], { encoding: "utf8" }).status;
    };
    assert.equal(build(list), 0);
    const built = readFileSync(join(folder, "src/psl.ts"), "utf8");
    assert.match(built, /"com zabc\.net"/);
    for (const end of ["zabc.ne", "zabc.net", "zabc.net\n"]) assert.equal(build(list.slice(0, list.indexOf("zabc.net")) + end), 1, JSON.stringify(end));
    assert.equal(readFileSync(join(folder, "src/psl.ts"), "utf8"), built);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("the site rule finds a subdomain check that skips the list", () => {
  assert.ok(unchecked('let parent = SiteStore.normalize(trusted)\nif key.hasSuffix("." + parent) { inherited = true }'));
  assert.ok(unchecked("if (candidate in exemptHosts) return true\ncandidate = candidate.substring(candidate.indexOf('.') + 1)"));
  assert.ok(unchecked("for (index in 0 until count) if (exemptHosts.contains(suffixHashes[index])) return true"));
  assert.ok(!unchecked('let parent = SiteStore.normalize(trusted)\nif key.hasSuffix("." + parent), !suffixes().contains(parent) { inherited = true }'));
  assert.ok(!unchecked('localSuffixes.contains { host.hasSuffix("." + $0) }'));
});
