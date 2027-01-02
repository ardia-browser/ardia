import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";

const SHARED = "mobile/shared/android/src/main/java/com/ardia";
const HELPER = `${SHARED}/browser/BrowserUrl.kt`;
const QUERY_STRINGS = [
  "apps/android/app/src/main/kotlin/com/ardia/android/browse/PageTranslation.kt",
  `${SHARED}/chatgpt/ChatGPTAuth.kt`,
  `${SHARED}/phone/PageTranslation.kt`,
  `${SHARED}/research/ResearchSearch.kt`,
];

const formDecodes = (source) => /\bURLDecoder\b|\bimport java\.net\.\*/.test(source);
const isTest = (path) => /\/src\/(?:test|androidTest)[^/]*\//.test(path);

test("Android reads + as a space only in query strings (#21251)", () => {
  assert.ok(formDecodes('java.net.URLDecoder.decode(value, "UTF-8")'));
  assert.ok(formDecodes("import java.net.URLDecoder as Decoder"));
  assert.ok(!formDecodes("BrowserUrl.percentDecoded(value)"));
  const sources = ["apps/android", "mobile"].flatMap((root) => files(root, (path) => /\.(?:kt|java)$/.test(path) && !isTest(path)));
  assert.ok(sources.length > 400);
  assert.ok(sources.some((path) => path.startsWith("apps/android/app/src/chromium/")));
  assert.deepEqual(sources.filter((path) => formDecodes(read(path))).sort(), [HELPER, ...QUERY_STRINGS].sort(), "use BrowserUrl.percentDecoded, or list a file that decodes a query string");
});
