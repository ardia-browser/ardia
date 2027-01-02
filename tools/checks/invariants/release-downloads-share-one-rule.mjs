import assert from "node:assert/strict";
import { test } from "node:test";
import { read, readCode, trackedFiles, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const RULE = "apps/dashboard/src/lib/release-downloads.ts";
const READERS = ["apps/dashboard/src/server/github.ts", "apps/dashboard/src/routes/_app/github.tsx", "scripts/dev/stats/github.mjs", "tools/checks/update-checks.mjs"];
const SOURCE = /^(?:apps|packages|scripts|tools)\/.*\.[cm]?[jt]sx?$/;
const SKIPPED = /\.test\.\w+$|^tools\/checks\/invariants\//;

const readsAssets = (code) => /\bdownload_count\b|\breleaseDownloads\b/.test(code) || (/\bassets\b/.test(code) && /\.downloads\b/.test(code));
const MAPPED_SORTED_OR_SHOWN = /\bdownloads: \w+\.download_count(?= [,}])|\b\w+\.downloads - \w+\.downloads\b|\bformat\w*\(\w+\.downloads(?=[,)])/g;
const COUNT = /\.(?:download_count|downloads)\b|[{,]\s*(?:download_count|downloads)\s*[,}]/;
const ASSET_NAME = /["'`\\]\.(?:dmg|zip)\b|\bappcast[^\n]*\.xml\b/;
const ownRule = (code) => readsAssets(code) && (ASSET_NAME.test(code) || COUNT.test(code.replace(MAPPED_SORTED_OR_SHOWN, "")));

test("release downloads are counted by one rule, so the dashboard and the stats report agree (#21087)", () => {
  const reading = trackedFiles().filter((path) => SOURCE.test(path) && !SKIPPED.test(path) && path !== RULE && readsAssets(read(path)));
  for (const path of READERS) assert.ok(reading.includes(path), `${path} reads release downloads`);
  assert.deepEqual(reading.filter((path) => ownRule(readCode(path))), [], `count release assets with downloadsOf from ${RULE}; elsewhere a count is only mapped, sorted by or passed to a format function`);
});

test("the release download check rejects a second counting rule (#21087)", () => {
  const rejected = (source) => ownRule(withoutComments(source, "a.ts"));
  const sources = [
    "const assets = raw.map((a) => ({ name: a.name, downloads: a.download_count })).sort((a, b) => b.downloads - a.downloads);",
    "const [{ assets }] = await releaseDownloads();",
    "const rows = release.assets.map((a) => [a.name, formatExact(a.downloads)]);",
    'const rows = release.assets.map((a) => formatCounted(a.downloads, "download"));',
  ];
  const names = ['a.name.endsWith(".zip")', "/\\.dmg$/.test(a.name)", 'a.name === "appcast.xml"'];
  const sums = ["sum + a.downloads", "sum + +a.downloads", "sum + Number(a.downloads)", "total += a.downloads ?? 0", "a.downloads + sum", "sum + a.download_count", "formatExact(a.downloads + sum)", 'formatCounted(a.downloads, sum + a.downloads)', "assets.map((a) => a.downloads)", "assets.reduce((sum, { downloads }) => sum + downloads, 0)"];
  for (const source of sources) {
    assert.equal(rejected(`${source} show(downloadsOf(assets, "dmg"), release.zip, release.appcast);`), false, source);
    for (const own of [...names, ...sums]) assert.equal(rejected(`${source} ${own};`), true, `${source} ${own}`);
  }
  assert.equal(rejected('unpack("Ardia.zip"); rate = visits.downloads / visits.total;'), false);
});
