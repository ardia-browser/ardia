import assert from "node:assert/strict";
import { test } from "node:test";
import { downloadsOf } from "../../../apps/dashboard/src/lib/release-downloads.ts";
import { testFolder } from "../../lib/test-folder.mjs";

const home = testFolder("ardia-stats-");
process.env.HOME = home;
process.env.USERPROFILE = home;
process.env.GH_TOKEN = "test";
const { github, releaseDownloads } = await import("./github.mjs");

const engines = (length) => Array.from({ length }, (_, i) => `engine-${i}`);
const TAGS = [...engines(250), "v0.2.54-nightly.1", "v0.2.53", "android-v0.1.0", "nightly", "v0.2.52"];
const downloads = (tag) => (tag.startsWith("v") ? 10 : 1);
const reply = (body, status = 200) => ({ ok: status === 200, status, json: async () => body, text: async () => JSON.stringify(body) });

function release(tag) {
  return {
    tag_name: tag,
    published_at: tag === "v0.2.52" ? "2026-11-30" : "2026-12-01",
    draft: false,
    prerelease: tag.includes("nightly"),
    assets: ["Ardia.dmg", "Ardia.zip"].map((name) => ({ name, download_count: downloads(tag) })),
  };
}

function fakeGitHub({ tags = TAGS, failingPage, failingTag } = {}) {
  return async (url, options) => {
    if (url.includes("/traffic/")) return reply(null);
    if (!url.endsWith("/graphql")) {
      if (url.endsWith("/git/matching-refs/tags/")) {
        return reply([...tags, "v0.1.0"].sort().map((tag) => ({ ref: `refs/tags/${tag}` })));
      }
      if (url.includes("/releases/tags/")) {
        const tag = url.split("/").at(-1);
        if (tag === failingTag) return reply({ message: "no" }, 502);
        return tags.includes(tag) ? reply(release(tag)) : reply({ message: "Not Found" }, 404);
      }
      const query = new URL(url).searchParams;
      const page = Number(query.get("page") ?? 1);
      const size = Number(query.get("per_page"));
      if (page === failingPage) return reply({ message: "no" }, 502);
      if ((page - 1) * size >= 1000) return reply({ message: "Only the first 1000 results are available." }, 422);
      return reply(tags.slice((page - 1) * size, page * size).map(release));
    }
    assert.doesNotMatch(options.body, /releases\(/, "GitHub refuses a GraphQL query over this many release assets");
    return reply({ data: { repository: { stargazerCount: 1, forkCount: 1, issues: { totalCount: 1 }, stargazers: { edges: [] } } } });
  };
}

test("release downloads cover app releases behind pages of engine builds", async (t) => {
  t.mock.method(globalThis, "fetch", fakeGitHub());
  assert.deepEqual((await releaseDownloads()).map((r) => r.version), ["0.2.54-nightly.1", "0.2.53", "nightly", "0.2.52"]);
});

test("a release's downloads add up every Mac build and leave out debug symbols", () => {
  const assets = Object.entries({
    "appcast-x86_64.xml": 267,
    "appcast.xml": 17860,
    "Ardia-0.2.53-linux-x64.deb": 50,
    "Ardia-0.2.53-windows-arm64-symbols.zip": 7,
    "Ardia-0.2.53-windows-x64-symbols.zip": 28,
    "Ardia-0.2.53-windows-x64-symbols.zip.sha256": 2,
    "Ardia-0.2.53-x86_64.dmg": 396,
    "Ardia-0.2.53-x86_64.zip": 461,
    "Ardia-0.2.53.dmg": 8427,
    "Ardia-0.2.53.zip": 31297,
  }).map(([name, downloads]) => ({ name, downloads }));
  const counts = (list) => Object.fromEntries(["dmg", "zip", "feed"].map((kind) => [kind, downloadsOf(list, kind)]));
  assert.deepEqual(counts(assets), { dmg: 8823, zip: 31758, feed: 18127 });
  assert.deepEqual(counts(assets.toReversed()), counts(assets));
  assert.deepEqual(counts([]), { dmg: 0, zip: 0, feed: 0 });
  for (const kind of [".dmg", "toString"]) assert.throws(() => downloadsOf([], kind), new RegExp(`unknown asset kind: ${kind}`));
});

test("a release page that fails is an error, not a shorter list", async (t) => {
  t.mock.method(globalThis, "fetch", fakeGitHub({ failingPage: 3 }));
  await assert.rejects(releaseDownloads(), /GitHub: 502/);
});

const MANY = ["v0.3.0-nightly.1", "nightly", ...engines(1000), "v0.2.53", "v0.2.52", "android-v0.1.0"];

test("the report counts older downloads and finds the latest stable version beyond the release limit", async (t) => {
  t.mock.method(globalThis, "fetch", fakeGitHub({ tags: MANY }));
  const report = await github({ now: Date.now(), since: 0 });
  assert.equal(report.dmg, 31);
  assert.equal(report.zips, 31);
  assert.equal(report.latest.version, "0.2.53");
});

test("release downloads include older app releases beyond GitHub's 1000-result limit", async (t) => {
  const fetch = t.mock.method(globalThis, "fetch", fakeGitHub({ tags: MANY }));
  const releases = await releaseDownloads();
  assert.deepEqual(releases.map((r) => r.version), ["0.3.0-nightly.1", "nightly", "0.2.53", "0.2.52"]);
  assert.equal(releases[2].assets[0].downloads, 10);
  const lookups = fetch.mock.calls.map((c) => c.arguments[0]).filter((url) => url.includes("/releases/tags/"));
  assert.deepEqual(lookups.map((url) => url.split("/").at(-1)).sort(), ["v0.1.0", "v0.2.52", "v0.2.53"]);
});

test("a short tenth page needs neither page eleven nor a tag lookup", async (t) => {
  const fetch = t.mock.method(globalThis, "fetch", fakeGitHub({ tags: [...engines(900), "nightly"] }));
  assert.deepEqual((await releaseDownloads()).map((r) => r.version), ["nightly"]);
  assert.equal(fetch.mock.callCount(), 10);
});

test("a failed lookup beyond the release limit does not silently shorten the report", async (t) => {
  t.mock.method(globalThis, "fetch", fakeGitHub({ tags: MANY, failingTag: "v0.2.53" }));
  await assert.rejects(releaseDownloads(), /GitHub: 502/);
});
