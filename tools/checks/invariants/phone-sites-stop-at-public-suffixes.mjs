import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const LIST = "public_suffix_list.dat";
const SITES = /\bSiteStore\.normalize\(|\b(?:trusted|exempt)Hosts\b|\bprivateExemptions\b/;
const SUBDOMAINS = /hasSuffix\(\s*"\."\s*\+|hasSuffix\(\s*"\.\\\(|endsWith\(\s*"\.\$|endsWith\(\s*"\."\s*\+|substringAfter\(\s*(?:'\.'|"\.")|indexOf\(\s*(?:'\.'|"\.")|\bpageSuffixHashes\b|\bsuffixHashes\b/;
const ASKS = /\bPublicSuffixes\.(?:contains|shared\.isSuffix)\(|\bpageIsPartOf\(/;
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

test("the site rule finds a subdomain check that skips the list", () => {
  assert.ok(unchecked('let parent = SiteStore.normalize(trusted)\nif key.hasSuffix("." + parent) { inherited = true }'));
  assert.ok(unchecked("if (candidate in exemptHosts) return true\ncandidate = candidate.substring(candidate.indexOf('.') + 1)"));
  assert.ok(unchecked("for (index in 0 until count) if (exemptHosts.contains(suffixHashes[index])) return true"));
  assert.ok(!unchecked('let parent = SiteStore.normalize(trusted)\nif key.hasSuffix("." + parent), !PublicSuffixes.contains(parent) { inherited = true }'));
  assert.ok(!unchecked('localSuffixes.contains { host.hasSuffix("." + $0) }'));
});
