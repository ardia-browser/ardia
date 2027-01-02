import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const LIST = "public_suffix_list.dat";
const SITES = /\bSiteStore\.normalize\(|\b(?:trusted|exempt)Hosts\b|\bprivateExemptions\b/;
const SUBDOMAINS = /hasSuffix\(\s*"\."\s*\+|hasSuffix\(\s*"\.\\\(|endsWith\(\s*"\.\$|endsWith\(\s*"\."\s*\+|substringAfter\(\s*(?:'\.'|"\.")|indexOf\(\s*(?:'\.'|"\.")|\bpageSuffixHashes\b|\bsuffixHashes\b/;
const ASKS = /(?:\bPublicSuffixes\.shared|[sS]uffixes\(\))\.(?:contains|isSuffix)\(|\bpageIsPartOf\(/;
const READERS = { "apps/ios/ArdiaUI/Sources/ArdiaShell/Core/PublicSuffixes.swift": "ruleCount", "mobile/shared/android/src/main/java/com/ardia/blocking/PublicSuffixes.kt": "RULE_COUNT" };
const HIDES_FAILURE = /\btry\?|\?\?\s*""|\.orEmpty\(\)|\?\.(?:bufferedReader|reader|use|useLines|readText)\b|\brunCatching\s*\{[^}]*\b(?:parse|read\w*|useLines)\(/;
const CHECKS_TRAILING_NEWLINE = /utf8\.last\s*==\s*UInt8\(ascii:\s*"\\n"\)|last\?\.isNewline\s*==\s*true|\.endsWith\(\s*(?:'\\n'|"\\n")\s*\)/;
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
  const listText = read(`apps/ios/ArdiaUI/Sources/ArdiaShell/Resources/${LIST}`);
  assert.ok(listText.endsWith("\n"), `${LIST} must end with a newline`);
  const rules = listText.split("\n").filter((line) => line.trim() && !line.startsWith("//")).length;
  for (const [path, name] of Object.entries(READERS)) {
    const code = withoutComments(read(path), path);
    assert.ok(!HIDES_FAILURE.test(code), `${path} hides that the list can't be read`);
    assert.ok(CHECKS_TRAILING_NEWLINE.test(code), `${path} must require a trailing newline in ${LIST}`);
    assert.equal(Number(code.match(new RegExp(`\\b${name} = ([\\d_]+)`))?.[1].replaceAll("_", "")), rules, `set ${name} in ${path} to the number of rules in ${LIST}`);
  }
  assert.ok(HIDES_FAILURE.test('let text = list.flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""'));
  assert.ok(HIDES_FAILURE.test("stream?.bufferedReader(Charsets.UTF_8)?.useLines { lines ->"));
  assert.ok(!CHECKS_TRAILING_NEWLINE.test('let lines = try String(contentsOf: list, encoding: .utf8).split(whereSeparator: \\.isNewline)'));
  assert.ok(!CHECKS_TRAILING_NEWLINE.test('InputStreamReader(list, Charsets.UTF_8.newDecoder()).buffered().useLines { lines ->'));
});

test("the site rule finds a subdomain check that skips the list", () => {
  assert.ok(unchecked('let parent = SiteStore.normalize(trusted)\nif key.hasSuffix("." + parent) { inherited = true }'));
  assert.ok(unchecked("if (candidate in exemptHosts) return true\ncandidate = candidate.substring(candidate.indexOf('.') + 1)"));
  assert.ok(unchecked("for (index in 0 until count) if (exemptHosts.contains(suffixHashes[index])) return true"));
  assert.ok(!unchecked('let parent = SiteStore.normalize(trusted)\nif key.hasSuffix("." + parent), !suffixes().contains(parent) { inherited = true }'));
  assert.ok(!unchecked('localSuffixes.contains { host.hasSuffix("." + $0) }'));
});
