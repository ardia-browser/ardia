import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";
import type { TabSpaces } from "../tabs/spaces.ts";
import type { FeedVisit } from "./historyFeed.ts";

const dependency = `data:text/javascript,${encodeURIComponent(`
  import { createStore } from ${JSON.stringify(import.meta.resolve("zustand/vanilla"))};
  export const state = { counts: [], read: null, visits: [], reads: 0 };
  export const useTabs = createStore(() => ({ incognito: false, spaces: { current: null, defaultId: null, known: [] } }));
  export const useSync = createStore(() => ({ profile: null, status: { isSyncing: false } }));
  export const syncData = useSync.getState;
  export const shownSpace = (sync) => sync.profile;
  export const selectedProfile = () => shownSpace(syncData());
  export const history = () => ({
    readBefore: () => {
      state.reads++;
      return state.read ?? Promise.resolve(state.visits);
    },
    clear: (since) => {
      state.visits = state.visits.filter((visit) => since !== null && visit.visitedAt < since);
    },
  });
  export const usageCountingWindow = () => (event) => state.counts.push(event);
  export const browserDatabase = () => null;
  export const readPreferences = () => ({});
  export const settled = async (call, fallback) => {
    try { return await call(); } catch { return fallback; }
  };
  export const pages = { forgetNightShadeVerdicts: async () => {}, clearsWebsiteDataSince: () => true };
  export const downloads = {}, blocking = {}, haptics = {}, searchEngines = [];
  export const appVersion = () => "", openTab = () => {}, dismissSearch = () => {}, openRemote = () => {},
    writePreference = () => {}, openNewTab = () => {}, countUsage = () => {}, markFailuresSeen = () => {},
    nightShadeDefaultChanged = () => {}, openExternal = () => {}, shareLinkList = () => {}, openPage = () => {},
    applySearchEngine = () => {}, showToast = () => {}, clearArchivedTabs = () => {}, currentTabs = () => {},
    setAutoArchiveInterval = () => {}, refreshAppIcon = () => {}, closeSettings = () => {}, currentPreferences = () => {},
    savePreference = () => {}, setPreference = () => {}, showPreference = () => {};
`)}`;

const stubbed = new Set([
  "../../platform/downloads", "../browse/store", "../history/store", "../pages/store", "../search/store", "../sync/actions",
  "../store/browserDatabase", "../store/database", "../sync/store", "../tabs/store", "../telemetry/telemetry", "../downloads/outcomes",
  "../page/actions", "../../platform/appInfo", "../app/haptics", "../../platform/blocking", "../../platform/pages",
  "../../platform/system", "../search/omnibox", "../toasts/store", "../settings/appIcon", "../settings/nav", "../settings/store",
].map((path) => new URL(path, import.meta.url).href));

const storeUrl = new URL("./store.ts", import.meta.url).href;
const settingsUrl = new URL("../settings/actions.ts", import.meta.url).href;
const hook = registerHooks({
  resolve(specifier, context, nextResolve) {
    const parent = context.parentURL;
    if ((parent !== storeUrl && parent !== settingsUrl) || !specifier.startsWith(".")) return nextResolve(specifier, context);
    if (stubbed.has(new URL(specifier, parent).href)) return { url: dependency, shortCircuit: true };
    return nextResolve(`${specifier}.ts`, context);
  },
});

const { state, useTabs, useSync } = await import(dependency) as {
  state: { counts: string[]; visits: FeedVisit[]; read: Promise<readonly FeedVisit[]> | null; reads: number };
  useTabs: { setState(patch: { incognito?: boolean; spaces?: TabSpaces }): void };
  useSync: { setState(patch: { profile: { syncId: string } | null }): void };
};
const { closeLibrary, loadHistory, openLibrary, useLibrary } = await import("./store.ts");
const { clearBrowsingData } = await import("../settings/actions.ts");
hook.deregister();

const urls = () => useLibrary.getState().history.map((entry) => entry.url);
const visit = (id: number, profileSyncId: string | null): FeedVisit => ({
  id,
  profileSyncId,
  url: `https://site-${id}.example/`,
  title: `Site ${id}`,
  visitedAt: id,
});

function deferred<T>() {
  let resolve: (value: T) => void = () => {};
  let reject: (error: Error) => void = () => {};
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

test.beforeEach(() => {
  state.read = null;
});

test("a history read that fails after entering Incognito does not count usage", async () => {
  const read = deferred<readonly FeedVisit[]>();
  state.read = read.promise;
  openLibrary("history");
  const loading = loadHistory();
  closeLibrary();
  useTabs.setState({ incognito: true });
  read.reject(new Error("read failed"));
  await loading;
  assert.equal(useLibrary.getState().historyFailed, true);
  assert.deepEqual(state.counts, []);
  useTabs.setState({ incognito: false });
  await loadHistory();
  assert.deepEqual(state.counts, ["history_load_failures"]);
  state.read = null;
});

test("clearing History from Library or Settings immediately drops cached rows and pre-clear reads", async () => {
  for (const libraryOpen of [true, false]) {
    const row = visit(1, null);
    state.visits = [row];
    openLibrary("history");
    await loadHistory();
    assert.deepEqual(urls(), [row.url]);
    if (!libraryOpen) closeLibrary();

    const beforeClear = deferred<readonly FeedVisit[]>();
    state.read = beforeClear.promise;
    const loading = loadHistory("site");
    const replacement = deferred<readonly FeedVisit[]>();
    state.read = replacement.promise;
    const reads = state.reads;
    const clearing = clearBrowsingData({ history: true, cache: false, cookies: false, archive: false }, "allTime");
    assert.deepEqual(urls(), []);
    assert.equal(useLibrary.getState().historyLoaded, false);
    await clearing;
    assert.equal(state.reads, reads + Number(libraryOpen));

    beforeClear.resolve([row]);
    await loading;
    assert.deepEqual(urls(), []);
    if (libraryOpen) {
      const failed = deferred<void>();
      const unsubscribe = useLibrary.subscribe((next) => {
        if (next.historyFailed) failed.resolve();
      });
      replacement.reject(new Error("read failed"));
      await failed.promise;
      unsubscribe();
      assert.deepEqual(urls(), []);
    }

    state.read = null;
    openLibrary("history");
    await loadHistory("");
    assert.deepEqual(urls(), []);
    closeLibrary();
  }
});

test("switching Spaces or changing membership drops cached History before the next read", async () => {
  const a = visit(1, "a");
  const b = visit(2, "b");
  const local = visit(3, null);
  const aScope = { current: "a", defaultId: "a", known: ["a", "b"] };
  useTabs.setState({ spaces: aScope });
  state.visits = [local, b, a];
  openLibrary("history");
  await loadHistory();
  assert.deepEqual(urls(), [local.url, a.url]);
  closeLibrary();

  const beforeSwitch = deferred<readonly FeedVisit[]>();
  state.read = beforeSwitch.promise;
  const loading = loadHistory("site");
  useTabs.setState({ spaces: { ...aScope, current: "b" } });
  openLibrary("history");
  assert.deepEqual(urls(), []);
  beforeSwitch.resolve(state.visits);
  await loading;
  assert.deepEqual(urls(), []);

  const bRead = deferred<readonly FeedVisit[]>();
  state.read = bRead.promise;
  const loadingB = loadHistory("");
  assert.deepEqual(urls(), []);
  bRead.reject(new Error("read failed"));
  await loadingB;
  assert.equal(useLibrary.getState().historyFailed, true);
  assert.deepEqual(urls(), []);

  state.read = null;
  await loadHistory("");
  assert.deepEqual(urls(), [b.url]);
  const search = deferred<readonly FeedVisit[]>();
  state.read = search.promise;
  const searching = loadHistory("site");
  search.reject(new Error("search failed"));
  await searching;
  assert.deepEqual(urls(), [b.url]);

  useTabs.setState({ spaces: { ...aScope, current: "b", defaultId: "b" } });
  assert.deepEqual(urls(), []);
  assert.equal(useLibrary.getState().historyFailed, false);
  state.read = null;
  await loadHistory("");
  assert.deepEqual(urls(), [local.url, b.url]);
  useSync.setState({ profile: { syncId: "a" } });
  assert.deepEqual(urls(), []);
  closeLibrary();
});
