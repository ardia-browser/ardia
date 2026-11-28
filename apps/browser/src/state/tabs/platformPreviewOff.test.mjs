import assert from "node:assert/strict";
import { test } from "node:test";

const { useBrowser } = await import("../browser/store.ts");
const { liveOf: live } = await import("./tabLive.ts");
const { canGoBack, canGoForward, goBack, goForward, historyItems } = await import("./navigation.ts");
const { tabDestination } = await import("../pages/urls.ts");
const { adoptKind, pendingRestore } = await import("./adoptIds.ts");
const { sessionFromSaved } = await import("../session/savedSession.ts");
await import("../../test-native/index.ts");

const S = () => useBrowser.getState();
const HISTORY = "ardia://history";
const BOOKMARKS = "ardia://bookmarks";

function webTab() {
  S().hydrate({});
  const w = S().createWindow({ url: "https://a.com/" });
  const id = S().windows[w].tabIds[0];
  S().updateTab(id, { url: "https://a.com/", title: "A" });
  return id;
}

test("preview off by default: app pages keep no history of their own, and back and forward follow the web view alone", async () => {
  const id = webTab();
  S().navigate(id, HISTORY);
  S().navigate(id, BOOKMARKS);
  assert.equal("appHistory" in S().tabs[id], false);
  assert.equal(tabDestination(S().tabs[id]), BOOKMARKS);
  assert.equal(canGoBack(id, live(id)), false);
  assert.equal(canGoForward(id, live(id)), false);
  goBack(id);
  goForward(id);
  assert.equal(tabDestination(S().tabs[id]), BOOKMARKS, "with nothing in the web view's history, back and forward do nothing");
  assert.deepEqual(await historyItems(id, -1), []);
  S().updateTab(id, { url: "https://a.com/2", page: { kind: "loaded", nav: { url: "https://a.com/2", seq: 99 } } }, { canGoBack: true });
  assert.equal(canGoBack(id, live(id)), true, "the web view's own back");
  assert.equal("appHistory" in S().tabs[id], false);
});

test("preview off by default: only the adopt kinds the engine knew before parse, and a segment is no pending restore", () => {
  assert.equal(adoptKind("segment:k"), null);
  assert.deepEqual(adoptKind("restore:k"), { kind: "restore", key: "k" });
  const id = webTab();
  const tab = S().tabs[id];
  assert.equal(pendingRestore({ ...tab, page: { kind: "adopted", adopt: "segment:k", nav: null } }), undefined);
});

test("preview off by default: a saved app history from a preview run is carried untouched and never read", () => {
  const kept = { entries: [{ url: "https://a.com/", title: "A" }, { url: HISTORY, title: "H" }], index: 1, kept: { index: 0, key: "tab-1" } };
  const damaged = { entries: [{ url: 5 }], index: 0 };
  const raw = {
    windows: [{ id: "w1", profileId: "default", tabIds: ["t1", "t2"], activeTabIds: { default: "t1" } }],
    tabs: [
      { id: "t1", windowId: "w1", profileId: "default", url: HISTORY, appHistory: kept },
      { id: "t2", windowId: "w1", profileId: "default", url: BOOKMARKS, appHistory: damaged },
    ],
  };
  const session = sessionFromSaved(raw);
  assert.equal(session.tabs.t1.url, HISTORY);
  assert.equal(session.tabs.t2.url, BOOKMARKS);
  assert.deepEqual(session.tabs.t1.appHistory, kept);
  assert.deepEqual(session.tabs.t2.appHistory, damaged);
  S().hydrate(session);
  assert.equal(canGoBack("t1", live("t1")), false, "the saved app history isn't walked");
});

test("preview off by default: starting plugins tells native nothing", async () => {
  const { pluginHost } = await import("../../test-native/shell.ts");
  const { startPlugins } = await import("../plugins/start.ts");
  startPlugins();
  assert.deepEqual(pluginHost.platformPreview, []);
});
