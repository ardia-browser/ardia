import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { production, read, root } from "../../../scripts/lib/gpui-source.mjs";

const RULE = "crates/state/src/public_suffixes.rs";
const SUBDOMAINS = new RegExp([
  String.raw`\bends_with\(\s*&?format!\(\s*"\.\{`,
  String.raw`\bends_with\(\s*&?\(?\s*"\."\s*\.\s*to_(?:owned|string)\(\)\s*\+`,
  String.raw`\bstrip_suffix\([^;{}]{0,80}?\)\s*\.\s*(?:is_some_and|and_then)\(\s*\|\w+\|\s*\w+\s*\.\s*(?:ends_with|strip_suffix)\(\s*'\.'`,
  String.raw`\bmatch_indices\(\s*'\.'\s*\)`,
  String.raw`\brest\s*\.\s*find\(\s*'\.'\s*\)`,
  String.raw`\bsplit_once\(\s*'\.'\s*\)\s*\.\s*map\(\s*\|\(_,\s*\w+\)`,
  String.raw`\bendsWith\(\s*(['"])\.\1\s*\+`,
].join("|"), "g");

const KNOWN = {
  "asks the public suffix list": {
    [RULE]: 1,
    "crates/app/src/content_blocker/scripts.rs": 1,
    "crates/state/src/engines.rs": 2,
  },
  "asks Chromium's public suffix list": {
    "crates/app/src/control_ops/sites.rs": 1,
    "crates/app/src/webkit/site_data.rs": 2,
    "crates/webkit/src/site_data.rs": 4,
    "crates/webkit/src/site_data/ledger.rs": 1,
  },
  "a name written in the code": {
    "crates/app/src/control_ops/challenge.rs": 1,
    "crates/import-readers/src/chromium_search_engine.rs": 1,
    "crates/omnibox/src/site_search.rs": 1,
    "crates/omnibox/src/url.rs": 2,
    "crates/state/src/unread.rs": 1,
    "crates/ui/src/live/mod.rs": 1,
    "crates/webkit/src/telemetry.rs": 1,
  },
  "a pattern whose author asks for subdomains": {
    "crates/app/src/plugins/v3/themes.rs": 1,
    "crates/browsing/src/air_traffic.rs": 1,
    "crates/webkit/src/url_match.rs": 2,
  },
  "a filter, cookie, certificate or search, which has its own standard": {
    "crates/browsing/src/history_index/mod.rs": 1,
    "crates/content-rules/src/lib.rs": 1,
    "crates/omnibox/src/suggest.rs": 1,
    "crates/ui/src/shell_widgets.rs": 1,
    "crates/ui/src/site/origin.rs": 1,
    "crates/webkit/src/certs.rs": 1,
    "crates/webkit/src/site_data/cookies.rs": 2,
  },
  "two filter rules, and a page script whose trusted sites are split by the public suffix list first": {
    "crates/webkit/src/content_rules/extras.rs": 3,
  },
};

const checks = (code) => production(code).match(SUBDOMAINS)?.length ?? 0;

test("a site chosen on a desktop covers its subdomains only after the public suffix list is asked, so www.com never stands for .com (#21309)", () => {
  const files = execFileSync("git", ["-C", root, "ls-files", "-z", "--", "crates/*.rs"], { encoding: "utf8" })
    .split("\0")
    .filter((path) => path && !/\/(?:tests|benches|proofs)\/|(?:_|\/)tests?\.rs$/.test(path));
  const found = Object.fromEntries(files.map((path) => [path, checks(read(path))]).filter(([, count]) => count > 0));
  const known = Object.assign({}, ...Object.values(KNOWN));
  const named = (counts) => Object.entries(counts).map(([path, count]) => `${path}: ${count}`).sort();
  assert.deepEqual(named(found), named(known), "compare a stored site with state::public_suffixes::site_covers; list a check here only when its name isn't a site someone chose, and lower the count when one goes");
});

test("keeping a site active and choosing its engine both ask the shared rule", () => {
  assert.match(production(read("crates/app/src/busy_tabs/sites.rs")), /\bsite_covers\(kept, page_host\)/);
  assert.match(production(read("crates/state/src/engines.rs")), /\blookup\(parent\)\.filter\(\|_\| site_covers\(parent, domain\)\)/);
  assert.match(production(read("crates/app/src/tab_lifecycle/memory_pressure.rs")), /"sites": crate::busy_tabs::engine_rules\(&settings\.keep_active_sites\)/);
});

test("every check of the ad blocker's trusted sites asks the shared rule, and uBlock Origin gets its own (#21341)", () => {
  assert.match(production(read("crates/ui/src/site/model.rs")), /fn blocker_covers\([^{]*\{\s*!directive\.contains\('\/'\) && state::public_suffixes::site_covers\(directive, host\)\s*\}/);
  assert.match(production(read("crates/app/src/content_blocker/scripts.rs")), /\.filter\(\|name\| site_covers\(name, host\)\)/);
  assert.equal(production(read("crates/app/src/control_ops/sites.rs")).match(/\.find\(\|e\| site_covers\(e, &site\)\)/g)?.length, 2);
  const webkit = production(read("crates/webkit/src/content_rules/extras.rs"));
  assert.match(webkit, /fn trusts\([\s\S]*?site_covers\(&site, host\)/);
  assert.match(webkit, /fn trusted_check\([\s\S]*?\.partition\(\|site\| is_public_suffix\(site\)\)/);
  assert.doesNotMatch(production(read("crates/webkit/src/content_rules/mac.rs")), /allowed_hosts\s*\.iter\(\)/);
  const ubo = read("crates/app/resources/ubo.sh");
  assert.match(ubo, /data: ardiaStopAtSharedNames\(this\.#map\)/);
  assert.equal(ubo.match(/this\.trustedSites\.ardiaSuffixesChanged\(\);/g)?.length, 2);
});

test("the site rule finds each way to write a subdomain check", () => {
  for (const code of [
    'page_host == kept || page_host.ends_with(&format!(".{kept}"))',
    'host.ends_with(&(".".to_owned() + site))',
    "host.strip_suffix(site).is_some_and(|front| front.ends_with('.'))",
    "domain.match_indices('.').find_map(|(dot, _)| lookup(&domain[dot + 1..]))",
    "match rest.find('.') { Some(dot) => rest = &rest[dot + 1..], None => return false }",
    "rest.split_once('.').map(|(_, parent)| parent)",
    "host === site || host.endsWith('.' + site)",
  ]) assert.equal(checks(code), 1, code);
  assert.equal(checks('site_covers(site, host) || name.ends_with(".json")'), 0);
  assert.equal(checks('#[cfg(test)]\nmod tests {\n    fn a() { host.ends_with(&format!(".{site}")); }\n}\n'), 0);
});
