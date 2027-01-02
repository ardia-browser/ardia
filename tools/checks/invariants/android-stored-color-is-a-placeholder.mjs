import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";

const revived = (source) => source.match(/\?:\s*parseTone\(/g) ?? [];

test("Android never falls back to a tab's stored color once its page was measured (#21013)", () => {
  assert.equal(revived("live ?: parseTone(tab.themeColor)").length, 1);
  assert.equal(revived("tones().orStored(tab.themeColor)").length, 0);
  const sources = files("apps/android/app/src/main", (path) => path.endsWith(".kt"));
  assert.ok(sources.length > 100);
  assert.deepEqual(sources.filter((path) => revived(read(path)).length), []);
  assert.match(read("apps/android/app/src/main/kotlin/com/ardia/android/browse/Browser.kt"), /live \?: if \(measured\) null else parseTone\(hex\)/);
});
