import assert from "node:assert/strict";
import { test } from "node:test";
import { read, readCode, trackedFiles, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const RULE = "apps/dashboard/src/lib/release-downloads.ts";
const READERS = ["apps/dashboard/src/server/github.ts", "apps/dashboard/src/routes/_app/github.tsx", "scripts/dev/stats/github.mjs", "tools/checks/update-checks.mjs"];
const SOURCE = /^(?:apps|packages|scripts|tools)\/.*\.[cm]?[jt]sx?$/;
const SKIPPED = /\.test\.\w+$|^tools\/checks\/invariants\//;

const readsDownloads = (code) => /\bdownload_count\b|\breleaseDownloads\b|\.downloads\b/.test(code);
const namesAssets = (code) => /["'`\\]\.(?:dmg|zip)\b|\bappcast[^\n]*\.xml\b/.test(code);
const addsCounts = (code) => /(?:[\w)\]]\s*\+|\+=)\s*\(?\s*[\w.?]+\.(?:download_count|downloads)\b|\.(?:download_count|downloads)\s*\+(?!\+|\s*["'`])/.test(code);
const skipsRule = (code) => /\bdownload_count\b/.test(code) && !/\bdownloadsOf\(/.test(code);
const ownRule = (code) => readsDownloads(code) && (namesAssets(code) || addsCounts(code) || skipsRule(code));

test("release downloads are counted by one rule, so the dashboard and the stats report agree (#21087)", () => {
  const reading = trackedFiles().filter((path) => SOURCE.test(path) && !SKIPPED.test(path) && path !== RULE && readsDownloads(read(path)));
  for (const path of READERS) assert.ok(reading.includes(path), `${path} reads release downloads`);
  assert.deepEqual(reading.filter((path) => ownRule(readCode(path))), [], `count release assets with downloadsOf from ${RULE}`);
});

test("the release download check rejects a second counting rule (#21087)", () => {
  const rejected = (source) => ownRule(withoutComments(source, "a.ts"));
  const mapped = 'const assets = raw.map((a) => ({ name: a.name, downloads: a.download_count })); downloadsOf(assets, "dmg");';
  const fetched = 'const [{ assets }] = await releaseDownloads(); downloadsOf(assets, "dmg");';
  const shown = "const rows = release.assets.toSorted((a, b) => b.downloads - a.downloads).map((a) => [a.name, `+${format(a.downloads)}`]);";
  for (const source of [mapped, fetched, shown]) {
    assert.equal(rejected(`${source} show(release.dmg, release.zip, release.appcast);`), false, source);
    for (const own of ['a.name.endsWith(".zip")', "/\\.dmg$/.test(a.name)", 'a.name === "appcast.xml"', "sum + a.downloads", "total += a.downloads", "sum + (a.downloads ?? 0)", "a.downloads + sum", "sum + a.download_count"]) assert.equal(rejected(`${source} ${own};`), true, `${source} ${own}`);
  }
  for (const fine of ['a.downloads + " downloads"', '"+" + a.downloads', "assets.toSorted((a, b) => +a.downloads - +b.downloads)"]) assert.equal(rejected(`${shown} ${fine};`), false, fine);
  assert.equal(rejected("raw.map((a) => a.download_count);"), true);
  assert.equal(rejected('unpack("Ardia.zip"); name.endsWith(".zip");'), false);
});
