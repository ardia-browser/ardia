import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const manifest = readFileSync(new URL("../android/app/src/main/AndroidManifest.xml", import.meta.url), "utf8");
const viewer = readFileSync(new URL("../android/app/src/main/java/com/ardia/browser/android/document/HtmlDocumentActivity.kt", import.meta.url), "utf8");

test("defines a separate narrow HTML viewer", () => {
  const activity = manifest.match(/<activity\b[^>]*android:name="\.document\.HtmlDocumentActivity"[\s\S]*?<\/activity>/)?.[0];
  assert.ok(activity);
  assert.match(activity, /android:exported="true"/);
  assert.deepEqual([...activity.matchAll(/<action android:name="([^"]+)"/g)].map((match) => match[1]), ["android.intent.action.VIEW"]);
  assert.deepEqual([...activity.matchAll(/<category android:name="([^"]+)"/g)].map((match) => match[1]), ["android.intent.category.DEFAULT"]);
  assert.deepEqual([...activity.matchAll(/<data\b([^>]+)\/>/g)].map((match) => match[1].trim()), ['android:scheme="content" android:mimeType="text/html"']);
});

test("HTML preview is offline and does not get the browser's page bridge", () => {
  assert.match(viewer, /checkUriPermission\(.*FLAG_GRANT_READ_URI_PERMISSION\)/);
  for (const setting of ["javaScriptEnabled", "allowFileAccess", "allowContentAccess"]) {
    assert.ok(viewer.includes(`settings.${setting} = false`));
  }
  assert.match(viewer, /settings\.blockNetworkLoads = true/);
  assert.match(viewer, /shouldOverrideUrlLoading\(.*\) = true/);
  assert.doesNotMatch(viewer, /addJavascriptInterface|addWebMessageListener|PageEngine/);
});
