import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read, readCode } from "../../../scripts/lib/gpui-source.mjs";

const STORE = "crates/mobile-store/src";
const ANDROID = "apps/android/app/src/main/kotlin";

const trims = (source) => [...source.matchAll(/DELETE FROM downloads WHERE state\b[\s\S]*?LIMIT/g)].map(([sql]) => sql);
const countsBoth = (sql) => (sql.match(/state IN \('failed', 'cancelled'\)/g) ?? []).length === 2;

test("trimming the phones' downloads counts failed and cancelled ones together (#13661)", () => {
  const old = "DELETE FROM downloads WHERE state = 'failed' AND id NOT IN (SELECT id FROM downloads WHERE state = 'failed' ORDER BY started_ms DESC LIMIT ?1)";
  assert.deepEqual(trims(old).map(countsBoth), [false]);
  const found = files(STORE, (path) => path.endsWith(".rs")).flatMap((path) => trims(read(path)));
  assert.equal(found.length, 1);
  assert.ok(found.every(countsBoth));
});

const TAB = /\b(?:loadBehind|openTab)\(/;
const retriesSafely = (body) => {
  const refuses = body.search(/if \(!DownloadRetries\.canOpen\(failed\.sourceUrl\)\) \{\s*notice\([^\n]*\)\s*return\s*\}/);
  const asks = body.search(/DownloadRetries\.withoutATab\(failed\)\?\.let \{\s*downloads\.ask\(it\)\s*return\s*\}/);
  return refuses >= 0 && refuses < asks && asks < body.search(TAB);
};

test("Android opens a tab for a retried download only when a tab can download it (#13661)", () => {
  const refuses = 'if (!DownloadRetries.canOpen(failed.sourceUrl)) {\n notice("No")\n return\n }\n';
  const asks = "DownloadRetries.withoutATab(failed)?.let {\n downloads.ask(it)\n return\n }\n";
  const opens = "openTab(failed.sourceUrl)";
  assert.deepEqual([opens, refuses + opens, asks + opens, opens + refuses + asks, refuses + asks + opens].map(retriesSafely), [false, false, false, false, true]);
  const openers = files(ANDROID, (path) => path.endsWith(".kt")).filter((path) => /\bretries\.opened\(/.test(readCode(path)));
  assert.deepEqual(openers, [`${ANDROID}/com/ardia/android/browse/Browser.kt`]);
  const code = readCode(openers[0]);
  assert.equal(code.match(/\bretries\.opened\(/g).length, 1);
  assert.ok(retriesSafely(code.split("fun retryDownload(")[1].split(/\n    }\n/)[0]));
});
