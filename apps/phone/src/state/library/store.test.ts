import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";
import type { PhoneInbox, SyncedProfile, SyncedView } from "../../platform/sync.ts";
import type { TabSpaces } from "../tabs/spaces.ts";
import type { FeedVisit } from "./historyFeed.ts";

const dependency = `data:text/javascript,${encodeURIComponent(`
  import { createStore } from ${JSON.stringify(import.meta.resolve("zustand/vanilla"))};
  export const state = { counts: [], read: null, visits: [], reads: 0, inbox: [], applied: [], view: null };
  export const useTabs = createStore(() => ({ incognito: false, spaces: { current: null, defaultId: null, known: [] } }));
  export const sync = {
    deviceId: () => null,
    inbox: async () => state.inbox,
    inboxApplied: async (ids) => { state.applied.push(...ids); },
    view: async () => state.view,
  };
  export const history = () => ({
    readBefore: () => {
      state.reads++;
      return state.read ?? Promise.resolve(state.visits);
    },
    removeVisits: (urls, profile) => {
      state.visits = state.visits.filter((visit) => visit.profileSyncId !== profile || !urls.includes(visit.url));
    },
    removeVisitsInSpace: (url, belongs) => {
      state.visits = state.visits.filter((visit) => visit.url !== url || !belongs(visit.profileSyncId));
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
    savePreference = () => {}, setPreference = () => {}, showPreference = () => {},
    applyTabSpaces = () => {}, setTabProfile = () => {}, showDeck = () => {}, useBrowse = {},
    isDemoSession = () => false, pasteText = () => {}, useOnboarding = {}, feedSources = () => {},
    noteStopSyncing = () => {}, labTrace = () => {}, receiveSentTabs = () => [], setIncognito = () => {},
    updateTabById = () => {}, TOAST_LONG_DURATION_MS = 0, updateToast = () => {};
`)}`;

const stubbed = new Set([
  "../../platform/downloads", "../browse/store", "../history/store", "../pages/store", "../search/store",
  "../store/browserDatabase", "../store/database", "../tabs/store", "../telemetry/telemetry", "../downloads/outcomes",
  "../app/launchFlags", "../../platform/sync", "../onboarding/store", "../settings/passwords", "../../platform/lab",
  "../page/actions", "../../platform/appInfo", "../app/haptics", "../../platform/blocking", "../../platform/pages",
  "../../platform/system", "../search/omnibox", "../toasts/store", "../settings/appIcon", "../settings/nav", "../settings/store",
].map((path) => new URL(path, import.meta.url).href));

const storeUrl = new URL("./store.ts", import.meta.url).href;
const settingsUrl = new URL("../settings/actions.ts", import.meta.url).href;
const syncActionsUrl = new URL("../sync/actions.ts", import.meta.url).href;
const syncStoreUrl = new URL("../sync/store.ts", import.meta.url).href;
const hookedParents = new Set([storeUrl, settingsUrl, syncActionsUrl, syncStoreUrl]);
const hook = registerHooks({
  resolve(specifier, context, nextResolve) {
    const parent = context.parentURL;
    if (!parent || !hookedParents.has(parent) || !specifier.startsWith(".") || specifier.endsWith(".ts")) return nextResolve(specifier, context);
    if (stubbed.has(new URL(specifier, parent).href)) return { url: dependency, shortCircuit: true };
    return nextResolve(`${specifier}.ts`, context);
  },
});

const { state, useTabs } = await import(dependency) as {
  state: {
    counts: string[];
    visits: FeedVisit[];
    read: Promise<readonly FeedVisit[]> | null;
    reads: number;
    inbox: PhoneInbox[];
    applied: number[];
    view: SyncedView | null;
  };
  useTabs: { setState(patch: { incognito?: boolean; spaces?: TabSpaces }): void };
};
const { closeLibrary, deleteHistoryEntries, loadHistory, openLibrary, useLibrary } = await import("./store.ts");
const { clearBrowsingData } = await import("../settings/actions.ts");
const { applyInbox } = await import("../sync/actions.ts");
const { EMPTY_VIEW, OFF_STATUS, useSync } = await import("../sync/store.ts");
hook.deregister();

const urls = () => useLibrary.getState().history.map((entry) => entry.url);
const visit = (id: number, profileSyncId: string | null): FeedVisit => ({
  id,
  profileSyncId,
  url: `https://site-${id}.example/`,
  title: `Site ${id}`,
  visitedAt: id,
});

function syncedView(syncId: string, history: SyncedProfile["history"] = []): SyncedView {
  return {
    ...EMPTY_VIEW,
    selectedProfileId: syncId,
    profiles: [{ syncId, name: syncId, color: null, icon: null, isDefault: true, theme: null, deviceTabs: [], pinned: { tiles: [], sections: [] }, bookmarks: [], history, sendTargets: null }],
  };
}

function deferred<T>() {
  let resolve: (value: T) => void = () => {};
  let reject: (error: Error) => void = () => {};
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function whenHistoryLoads() {
  const loaded = deferred<void>();
  const unsubscribe = useLibrary.subscribe((next) => {
    if (next.historyLoaded) {
      unsubscribe();
      loaded.resolve();
    }
  });
  return loaded.promise;
}

test.beforeEach(() => {
  state.read = null;
  useSync.setState({ view: EMPTY_VIEW, status: OFF_STATUS });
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
  useSync.setState({ view: syncedView("a"), status: { ...OFF_STATUS, isEnabled: true } });
  assert.deepEqual(urls(), []);
  closeLibrary();
});

test("Mac History inbox removals drop open and closed caches and discard reads started before deletion", async () => {
  const removed = visit(4, "a");
  const unassigned = { ...removed, id: 3, profileSyncId: null };
  const otherSpace = { ...removed, id: 2, profileSyncId: "b" };
  const remaining = visit(1, "a");
  useTabs.setState({ spaces: { current: "a", defaultId: "a", known: ["a", "b"] } });
  const view = syncedView("a");
  useSync.setState({ view, status: { ...OFF_STATUS, isEnabled: true } });
  state.view = view;
  for (const open of [true, false]) {
    state.visits = [removed, unassigned, otherSpace, remaining];
    openLibrary("history");
    await loadHistory();
    assert.deepEqual(urls(), [removed.url, remaining.url]);
    if (!open) closeLibrary();

    const stale = deferred<readonly FeedVisit[]>();
    state.read = stale.promise;
    const loading = loadHistory("site");
    const replacement = deferred<readonly FeedVisit[]>();
    state.read = replacement.promise;
    const reloaded = open ? whenHistoryLoads() : null;
    const reads = state.reads;
    const id = Number(open) + 1;
    state.inbox = [{ id, received: [], removals: [{ profileSyncId: "a", urls: [removed.url], includesUnassigned: true }] }];
    await applyInbox();
    assert.equal(state.applied.at(-1), id);
    assert.deepEqual(state.visits, [otherSpace, remaining]);
    assert.equal(state.reads, reads + Number(open));
    assert.deepEqual(urls(), []);

    stale.resolve([removed, unassigned, otherSpace, remaining]);
    await loading;
    assert.deepEqual(urls(), []);

    state.read = null;
    if (open) {
      replacement.resolve([otherSpace, remaining]);
      await reloaded;
    } else {
      openLibrary("history");
      await loadHistory();
    }
    assert.deepEqual(urls(), [remaining.url]);
    closeLibrary();
  }
});

test("Mac-only rows follow sync snapshots even when no local visits changed", async () => {
  const mac = visit(1, "a");
  const previous = syncedView("a", [{ url: mac.url, title: mac.title, lastVisit: mac.visitedAt, visits: 1 }]);
  const removed = syncedView("a");
  state.visits = [];
  useSync.setState({ view: previous, status: { ...OFF_STATUS, isEnabled: true } });
  openLibrary("history");
  await loadHistory();
  assert.deepEqual(urls(), [mac.url]);
  closeLibrary();

  const stale = deferred<readonly FeedVisit[]>();
  state.read = stale.promise;
  const loading = loadHistory();
  useSync.setState({ view: removed });
  assert.deepEqual(urls(), []);
  stale.resolve([]);
  await loading;
  assert.deepEqual(urls(), []);

  state.read = null;
  useSync.setState({ view: previous });
  openLibrary("history");
  await loadHistory();
  assert.deepEqual(urls(), [mac.url]);
  state.view = removed;
  state.inbox = [{ id: 100, received: [], removals: [{ profileSyncId: "a", urls: [mac.url], includesUnassigned: false }] }];
  const reloaded = whenHistoryLoads();
  const reads = state.reads;
  await applyInbox();
  await reloaded;
  assert.equal(state.reads, reads + 1);
  assert.deepEqual(urls(), []);
  closeLibrary();
});

test("a History Delete callback from another Space leaves both Spaces' visits alone", async () => {
  const a = visit(1, "a");
  const b = { ...a, id: 2, profileSyncId: "b" };
  const spaces = { current: "a", defaultId: "a", known: ["a", "b"] };
  useTabs.setState({ spaces });
  state.visits = [b, a];
  openLibrary("history");
  await loadHistory();
  const { history: rows, historyScope: scope } = useLibrary.getState();
  const deleteFromA = () => deleteHistoryEntries(scope, rows);
  assert.deepEqual(urls(), [a.url]);

  useTabs.setState({ spaces: { ...spaces, current: "b" } });
  await loadHistory();
  assert.deepEqual(urls(), [b.url]);
  await deleteFromA();
  assert.deepEqual(state.visits, [b, a]);
  assert.deepEqual(urls(), [b.url]);

  const bFeed = useLibrary.getState();
  await deleteHistoryEntries(bFeed.historyScope, bFeed.history);
  assert.deepEqual(state.visits, [a]);
  assert.deepEqual(urls(), []);
  closeLibrary();
});
