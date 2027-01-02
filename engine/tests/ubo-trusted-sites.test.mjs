import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, test } from "node:test";
import vm from "node:vm";

import { OfflineError, patchedUblock } from "../../scripts/lib/ublock-pinned.mjs";

const UBO_SCRIPT = new URL("../../crates/app/resources/ubo.sh", import.meta.url);
const COVERAGE = JSON.parse(readFileSync(new URL("../../crates/browsing/tests/vectors/site-coverage.json", import.meta.url), "utf8"));
const DEFAULTS = ["chrome-extension-scheme", "moz-extension-scheme"];

let built;
after(async () => (await built?.catch(() => undefined))?.remove());

async function blocker(t) {
  built ??= patchedUblock(UBO_SCRIPT).then(async ({ ext, remove }) => {
    const load = (file) => import(new URL(file, ext).href);
    const [{ TrustedSiteManager }, { default: suffixes }, { default: punycode }] = await Promise.all([
      load("js/trusted-sites.js"),
      load("js/publicsuffix.js"),
      load("lib/punycode.js"),
    ]);
    const list = readFileSync(new URL("assets/thirdparties/publicsuffix.org/list/effective_tld_names.dat", ext), "utf8");
    const storage = readFileSync(new URL("js/storage.js", ext), "utf8");
    return { TrustedSiteManager, suffixes, readList: () => suffixes.parse(list, punycode.toASCII), storage, remove };
  });
  try {
    return await built;
  } catch (error) {
    if (!(error instanceof OfflineError)) throw error;
    t.skip(error.message);
  }
}

const trusting = ({ TrustedSiteManager }, lines) => {
  const sites = new TrustedSiteManager();
  sites.fromLines([...DEFAULTS, ...lines]);
  return sites;
};

const inPage = (sites, url) => {
  const { data, match } = sites.getMatcher();
  const entries = JSON.stringify(Array.from(data).filter(([key]) => key !== "#"));
  return vm.runInNewContext(`Boolean((${match})(new Map(${entries}), ${JSON.stringify(url)}, ${JSON.stringify(new URL(url).hostname)}))`);
};

test("trusted sites loaded before the public suffix list cover their subdomains once it is read", async (t) => {
  const ublock = await blocker(t);
  if (!ublock) return;
  const sites = trusting(ublock, ["example.com", "com"]);
  assert.equal(sites.isTrusted("https://www.example.com/"), true);
  assert.equal(sites.isTrusted("https://other.com/"), false);
  ublock.readList();
  sites.ardiaSuffixesChanged();
  assert.equal(sites.isTrusted("https://news.example.com/"), true);
  assert.equal(sites.isTrusted("https://other.com/"), false);
  for (const read of ["ubolog('Loaded PSL from selfie');", "psl.parse(content, punycode.toASCII);"]) {
    const next = ublock.storage.slice(ublock.storage.indexOf(read) + read.length).trimStart();
    assert.ok(next.startsWith("this.trustedSites.ardiaSuffixesChanged();"), read);
  }
});

test("uBlock Origin trusts the same hosts as Ardia's own checks, in its background page and in pages (#21341)", async (t) => {
  const ublock = await blocker(t);
  if (!ublock) return;
  ublock.readList();
  assert.ok(COVERAGE.length > 9);
  for (const { stored, off, on } of COVERAGE) {
    for (const site of stored.filter((name) => !name.startsWith("www.www."))) {
      const sites = trusting(ublock, [site.replace(/^www\./, "")]);
      for (const [hosts, trusted] of [[off, true], [on, false]]) {
        for (const host of hosts) {
          const url = `https://${host.toLowerCase().replace(/\.$/, "")}/a`;
          assert.equal(sites.isTrusted(url), trusted, `${site} ${host}`);
          assert.equal(inPage(sites, url), trusted, `${site} ${host} in the page`);
        }
      }
    }
  }
});

test("stored lines, extension pages, addresses and handwritten rules keep their meaning", async (t) => {
  const ublock = await blocker(t);
  if (!ublock) return;
  ublock.readList();
  const lines = ["# note", "/^https:\\/\\/a\\.test\\//", "127.0.0.1", "com", "https://*.org/shop*"];
  const sites = trusting(ublock, lines);
  assert.deepEqual(sites.toLines().toSorted(), [...DEFAULTS, ...lines].toSorted());
  for (const [url, trusted] of [
    ["http://abcdef.chrome-extension-scheme/", true],
    ["http://127.0.0.1/", true],
    ["https://a.test/", true],
    ["https://b.test/", false],
    ["https://www.com/", true],
    ["https://example.com/", false],
  ]) assert.equal(sites.isTrusted(url), trusted, url);
  const both = trusting(ublock, ["example.com", "news.example.com", "com"]);
  assert.equal(both.toggle("https://a.news.example.com/", "", false), -2);
  assert.deepEqual(both.toLines().toSorted(), [...DEFAULTS, "com"].toSorted());
  assert.equal(sites.toggle("https://www.com/", "", false), -1);
  assert.equal(sites.isTrusted("https://www.com/"), false);
  assert.ok(!sites.toLines().includes("com"));
});
