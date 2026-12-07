import assert from "node:assert/strict";
import test from "node:test";
import { mergeNativeState } from "../../../../../packages/phone/src/statePatch.ts";

const full = { title: "News", progress: 0.3, isLoading: true, canGoBack: false, canGoForward: false, url: "https://news.example/", failure: { kind: "network", title: "Offline" } };

test("a page sends its whole state once, then only the fields that changed, and the merged state equals the page's", () => {
  let shown = mergeNativeState(undefined, full)!;
  shown = mergeNativeState(shown, { patch: true, progress: 0.35 })!;
  shown = mergeNativeState(shown, { patch: true, progress: 1, isLoading: false, cleared: ["failure"] })!;
  assert.deepEqual(shown, { title: "News", progress: 1, isLoading: false, canGoBack: false, canGoForward: false, url: "https://news.example/" });
  assert.equal("failure" in shown, false);
});

test("a whole state replaces what came before, so fields it lacks are gone", () => {
  const shown = mergeNativeState({ ...full, themeColor: "#fff" }, { title: "Next", progress: 0, isLoading: true, canGoBack: true, canGoForward: false });
  assert.equal(shown!.themeColor, undefined);
  assert.equal(shown!.url, undefined);
});

test("a change with nothing to apply it to is refused rather than read as a whole page", () => {
  assert.equal(mergeNativeState(undefined, { patch: true, progress: 0.5 }), null);
});
