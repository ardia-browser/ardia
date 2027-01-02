import assert from "node:assert/strict";
import { test } from "node:test";
import { read, readCode, trackedFiles, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const RULE = "apps/dashboard/src/lib/release-downloads.ts";
const COUNTERS = ["apps/dashboard/src/server/github.ts", "scripts/dev/stats/github.mjs"];
const SOURCE = /^(?:apps|packages|scripts|tools)\/.*\.[cm]?[jt]sx?$/;
const SKIPPED = /\.test\.\w+$|^tools\/checks\/invariants\//;

const ownRule = (code) =>
  /\bdownload_count\b/.test(code) && (/["'`\\]\.(?:dmg|zip)\b|\bappcast[^\n]*\.xml\b/.test(code) || /[+]=?\s*[\w.]+\.download_count\b/.test(code) || !/\bdownloadsOf\(/.test(code));

test("release downloads are counted by one rule, so the dashboard and the stats report agree (#21087)", () => {
  const counting = trackedFiles().filter((path) => SOURCE.test(path) && !SKIPPED.test(path) && read(path).includes("download_count"));
  for (const path of COUNTERS) assert.ok(counting.includes(path), `${path} reads GitHub's download counts`);
  assert.deepEqual(counting.filter((path) => ownRule(readCode(path))), [], `count release assets with downloadsOf from ${RULE}`);
});

test("the release download check rejects a second counting rule (#21087)", () => {
  const rejected = (source) => ownRule(withoutComments(source, "a.ts"));
  const mapped = "const assets = raw.map((a) => ({ name: a.name, downloads: a.download_count }));";
  assert.equal(rejected(`${mapped} const release = { dmg: downloadsOf(assets, "dmg"), appcast: downloadsOf(assets, "feed") }; total(release.dmg);`), false);
  assert.equal(rejected(mapped), true);
  for (const own of ['a.name.endsWith(".zip")', "/\\.dmg$/.test(a.name)", 'a.name === "appcast.xml"', "s + a.download_count"]) assert.equal(rejected(`${mapped} downloadsOf(assets, "dmg"); ${own};`), true, own);
});
