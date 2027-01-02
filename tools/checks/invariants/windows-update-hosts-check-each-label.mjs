import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";
import { isValidWindowsPublishedUnder } from "../../../scripts/release/windows-feed-check.mjs";

const CORE = "crates/update-core/src/windows.rs";
const VECTORS = "crates/import-core/tests/update-vectors.json";
const BROKEN_HOSTS = ["example..com", "-example.com", "example.com-", "example-.com", "a.-b.com", `${"a".repeat(64)}.com`];
const WHOLE_HOSTS = ["github.com", "my-host.example.com", "127.0.0.1", `${"a".repeat(63)}.com`];

const hostChecksOutsideLabels = (source) => {
  const code = production(source);
  const problems = [];
  const prefix = functionBody(code, "is_valid_windows_published_under") ?? "";
  if (!/if\s+!is_valid_host\(host\)\s*\{\s*return false;\s*\}/.test(prefix)) problems.push("the prefix check must refuse a host that is_valid_host refuses");
  if (/\bhost\s*\.\s*(?:bytes|chars|starts_with|ends_with|contains)\s*\(/.test(prefix)) problems.push("the prefix check reads the host outside is_valid_host");
  if (!/\bhost\s*\.\s*split\('\.'\)\s*\.\s*all\(/.test(functionBody(code, "is_valid_host") ?? "")) problems.push("is_valid_host must check every label");
  return problems;
};

const hostOf = (prefix) => /^https?:\/\/([^/:]*)/.exec(prefix)?.[1];

test("Windows update hosts are checked label by label in update-core and the release check (#21320)", () => {
  const source = read(CORE);
  assert.deepEqual(hostChecksOutsideLabels(source), []);
  const wholeHost = source.replace("if !is_valid_host(host) {", "if host.is_empty() || host.starts_with('.') || host.ends_with('.') || !host.bytes().all(is_valid_host_byte) {");
  assert.notEqual(wholeHost, source);
  assert.equal(hostChecksOutsideLabels(wholeHost).length, 2);
  const firstLabel = source.replace("host.split('.').all(", "host.split('.').take(1).all(");
  assert.notEqual(firstLabel, source);
  assert.equal(hostChecksOutsideLabels(firstLabel).length, 1);

  for (const host of BROKEN_HOSTS) assert.equal(isValidWindowsPublishedUnder(`https://${host}/feed/`), false, host);
  for (const host of WHOLE_HOSTS) assert.equal(isValidWindowsPublishedUnder(`https://${host}/feed/`), true, host);
});

test("the shared update vectors keep a refused case for each kind of malformed host (#21320)", () => {
  const refused = JSON.parse(read(VECTORS)).windows.filter(({ outcome }) => outcome.error === "manifest").map(({ publishedUnder }) => hostOf(publishedUnder));
  const kinds = {
    "an empty label": (host) => host.includes(".."),
    "a label starting with a hyphen": (host) => /(?:^|\.)-/.test(host),
    "a label ending with a hyphen": (host) => /-(?:\.|$)/.test(host),
    "a label over 63 bytes": (host) => host.split(".").some((label) => label.length > 63),
  };
  for (const [kind, matches] of Object.entries(kinds)) assert.ok(refused.some(matches), kind);
});
