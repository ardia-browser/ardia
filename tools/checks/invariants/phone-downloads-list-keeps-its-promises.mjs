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

test("Android asks whether an address can be opened before it retries a download (#13661)", () => {
  const openers = files(ANDROID, (path) => path.endsWith(".kt")).filter((path) => /\bretries\.opened\(/.test(readCode(path)));
  assert.deepEqual(openers, [`${ANDROID}/com/ardia/android/browse/Browser.kt`]);
  const body = readCode(openers[0]).split("fun retryDownload(")[1].split(/\n    }\n/)[0];
  const guard = body.search(/if \(!DownloadRetries\.canOpen\(failed\.sourceUrl\)\) \{\s*notice\([^\n]*\)\s*return\s*\}/);
  const tabless = body.search(/DownloadRetries\.withoutATab\(failed\)\?\.let \{\s*downloads\.ask\(it\)\s*return\s*\}/);
  assert.ok(tabless > guard && tabless < body.indexOf("loadBehind(") && tabless < body.indexOf("openTab("));
  assert.ok(guard >= 0 && guard < body.indexOf("loadBehind(") && guard < body.indexOf("openTab("));
});
