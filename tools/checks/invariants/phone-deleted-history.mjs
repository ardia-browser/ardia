import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

test("iPhone carries the core's deleted pages into live and saved navigation", () => {
  const runtime = read("apps/ios/ArdiaRuntime/Sources/ArdiaRuntime/LiveServices.swift");
  const tab = read("apps/ios/ArdiaUI/Sources/ArdiaWeb/Host/WebTab.swift");
  assert.ok(runtime.includes("takeGonePages()") && runtime.includes("gone.covers("));
  assert.ok(tab.includes("forgetHistory") && tab.includes("SessionHistory") && tab.includes("historyTarget("));
});

test("Android carries the core's deleted pages into live and saved navigation", () => {
  const browser = read("apps/android/app/src/main/kotlin/com/ardia/android/browse/Browser.kt");
  const page = read("mobile/shared/android/src/main/java/com/ardia/browser/WebViewPage.kt");
  assert.ok(browser.includes("takeGonePages()") && browser.includes("gone.covers("));
  assert.ok(page.includes("forgetHistory") && page.includes("historyStep(") && page.includes("SavedHistory"));
  assert.doesNotMatch(page, /canGo(?:Back|Forward) = web\.canGo/);
});
