import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { create } from "zustand";
import { nodeDatabase } from "../../../test/nodeDatabase.ts";
import * as inputLimitsModule from "../../lib/inputLimits.ts";
import * as browserDatabaseModule from "../store/browserDatabase.ts";
import { migrate } from "../store/schema.ts";
import * as readingListModule from "./readingList.ts";

const DIR = dirname(fileURLToPath(import.meta.url));
const STORE_PATH = resolve(DIR, "readingListStore.ts");

type SyncItem = { url: string; title: string; addedAt: number; readAt: number | null };
type SyncProfile = { syncId: string; isDefault: boolean; readingList?: SyncItem[] };

type HarnessSyncState = {
  loaded: boolean;
  revision: number;
  status: { isEnabled: boolean };
  view: { profiles: SyncProfile[] };
};

function createHarness({
  enabled = false,
  profiles = [],
  saveHandler,
  removeHandler,
}: {
  enabled?: boolean;
  profiles?: SyncProfile[];
  saveHandler?: (item: { url: string; title: string; addedAt: number; readAt?: number | null; profileSyncId?: string | null; fromPrivateTab?: boolean }) => Promise<boolean>;
  removeHandler?: (item: { url: string; profileSyncId?: string | null }) => Promise<boolean>;
} = {}) {
  const db = nodeDatabase();
  migrate(db);

  const useSync = create<HarnessSyncState>()(() => ({
    loaded: enabled,
    revision: 0,
    status: { isEnabled: enabled },
    view: { profiles },
  }));
  const useTabs = create<{ incognito: boolean }>()(() => ({ incognito: false }));

  const saveCalls: Array<{ url: string; title: string; addedAt: number; readAt?: number | null; profileSyncId?: string | null }> = [];
  const removeCalls: Array<{ url: string; profileSyncId?: string | null }> = [];
  const opened: Array<{ url: string; title: string }> = [];
  const usages: string[] = [];

  const mocks: Record<string, unknown> = {
    react: { useEffect: () => undefined },
    zustand: { create },
    "../../lib/inputLimits": inputLimitsModule,
    "../../platform/sync": {
      sync: {
        saveReadingListItem: async (item: { url: string; title: string; addedAt: number; readAt?: number | null; profileSyncId?: string | null; fromPrivateTab?: boolean }) => {
          saveCalls.push(item);
          return saveHandler ? saveHandler(item) : true;
        },
        removeReadingListItem: async (item: { url: string; profileSyncId?: string | null }) => {
          removeCalls.push(item);
          return removeHandler ? removeHandler(item) : true;
        },
      },
    },
    "../pages/store": {
      settled: async <T,>(fn: () => Promise<T>, fallback: T) => {
        try {
          return await fn();
        } catch {
          return fallback;
        }
      },
    },
    "../store/browserDatabase": browserDatabaseModule,
    "../store/database": { browserDatabase: () => db },
    "../sync/store": {
      shownSpace: (state: HarnessSyncState) => state.view.profiles[0] ?? null,
      syncData: () => useSync.getState(),
      useSync,
    },
    "../tabs/tabIndex": { liveTab: () => null },
    "../tabs/tabModels": { isSyncableUrl: (u: string) => u.startsWith("http://") || u.startsWith("https://") },
    "../tabs/store": { useTabs },
    "../telemetry/telemetry": { countUsage: (name: string) => usages.push(name) },
    "./readingList": readingListModule,
    "./store": { openFromLibrary: (url: string, title: string) => opened.push({ url, title }) },
  };

  const source = readFileSync(STORE_PATH, "utf8");
  const transpiled = ts.transpileModule(source, {
    fileName: STORE_PATH,
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true },
  }).outputText;
  const fallbackRequire = createRequire(STORE_PATH);
  const exportsObj: Record<string, unknown> = {};
  const moduleObj = { exports: exportsObj };
  const customRequire = (specifier: string): unknown => (specifier in mocks ? mocks[specifier] : fallbackRequire(specifier));
  new Function("exports", "require", "module", "__filename", "__dirname", transpiled)(exportsObj, customRequire, moduleObj, STORE_PATH, dirname(STORE_PATH));

  const store = moduleObj.exports as {
    useReadingList: { getState: () => { items: readonly readingListModule.ReadingListItem[]; scope: string; loaded: boolean } };
    loadReadingList: () => void;
    reconcileActiveProfile: () => void;
    isUrlInReadingList: (url: string) => boolean;
    addToReadingList: (url: string, title: string, isPrivate: boolean) => "added" | "alreadySaved" | "invalid";
    removeFromReadingList: (url: string) => boolean;
    setReadingListRead: (url: string, read: boolean) => void;
    toggleReadingListRead: (item: { url: string; readAt: number | null }) => void;
    openReadingListItem: (url: string, title: string) => void;
  };

  return {
    db,
    useSync,
    useTabs,
    store,
    saveCalls,
    removeCalls,
    opened,
    usages,
    emitProfiles(nextProfiles: SyncProfile[], isEnabled = true, loaded = true) {
      useSync.setState((prev) => ({
        loaded,
        revision: prev.revision + 1,
        status: { isEnabled },
        view: { profiles: nextProfiles },
      }));
    },
  };
}

const flush = async () => {
  for (let i = 0; i < 8; i += 1) await Promise.resolve();
};

test("local reading list rejects private and non-web URLs, saves, toggles read, opens, and deletes", () => {
  const { db, store, opened, usages } = createHarness();
  assert.equal(store.addToReadingList("https://example.com/private", "Private", true), "invalid");
  assert.equal(store.addToReadingList("about:blank", "Blank", false), "invalid");
  assert.equal(store.addToReadingList("https://example.com/article", "Article", false), "added");
  assert.equal(store.addToReadingList("https://example.com/article", "Article", false), "alreadySaved");
  assert.equal(store.isUrlInReadingList("https://example.com/article"), true);
  assert.equal(store.useReadingList.getState().items.length, 1);
  assert.equal(store.useReadingList.getState().items[0]!.readAt, null);

  store.openReadingListItem("https://example.com/article", "Article");
  assert.deepEqual(opened, [{ url: "https://example.com/article", title: "Article" }]);
  assert.ok(store.useReadingList.getState().items[0]!.readAt !== null);

  store.toggleReadingListRead(store.useReadingList.getState().items[0]!);
  assert.equal(store.useReadingList.getState().items[0]!.readAt, null);

  assert.equal(store.removeFromReadingList("https://example.com/article"), true);
  assert.equal(store.useReadingList.getState().items.length, 0);
  assert.equal(browserDatabaseModule.readReadingListRows(db, "").length, 0);
  assert.deepEqual(usages, ["reading_list_added", "reading_list_opened", "reading_list_removed"]);
  db.close();
});

test("synced add does not flicker or drop the row when the Promise resolves before sync.view arrives", async () => {
  let resolveSave!: (value: boolean) => void;
  const h = createHarness({
    enabled: true,
    profiles: [{ syncId: "p-1", isDefault: true, readingList: [] }],
    saveHandler: () => new Promise<boolean>((resolve) => { resolveSave = resolve; }),
  });

  h.store.loadReadingList();
  assert.equal(h.store.addToReadingList("https://example.com/late-view", "Late View", false), "added");
  const addedAt = h.store.useReadingList.getState().items[0]!.addedAt;
  await flush();

  resolveSave(true);
  await flush();

  assert.equal(h.store.useReadingList.getState().items.length, 1);
  assert.equal(browserDatabaseModule.readReadingListRows(h.db, "p-1")[0]?.syncState, "pendingSave");

  h.emitProfiles([{
    syncId: "p-1",
    isDefault: true,
    readingList: [{ url: "https://example.com/late-view", title: "Late View", addedAt, readAt: null }],
  }]);

  assert.equal(h.store.useReadingList.getState().items.length, 1);
  assert.equal(browserDatabaseModule.readReadingListRows(h.db, "p-1")[0]?.syncState, "synced");
  h.db.close();
});

test("synced add settles to synced when sync.view arrives before the Promise resolves", async () => {
  let h!: ReturnType<typeof createHarness>;
  h = createHarness({
    enabled: true,
    profiles: [{ syncId: "p-1", isDefault: true, readingList: [] }],
    saveHandler: async (item) => {
      h.emitProfiles([{
        syncId: "p-1",
        isDefault: true,
        readingList: [{ url: item.url, title: item.title, addedAt: item.addedAt, readAt: item.readAt ?? null }],
      }]);
      return true;
    },
  });

  h.store.loadReadingList();
  assert.equal(h.store.addToReadingList("https://example.com/early-view", "Early View", false), "added");
  await flush();

  assert.equal(h.store.useReadingList.getState().items.length, 1);
  assert.equal(browserDatabaseModule.readReadingListRows(h.db, "p-1")[0]?.syncState, "synced");
  h.db.close();
});

test("enabling sync adopts unassigned local items and pushes them to the default profile", async () => {
  const h = createHarness({ enabled: false, profiles: [] });
  h.store.addToReadingList("https://example.com/local-first", "Local First", false);
  assert.equal(browserDatabaseModule.readReadingListRows(h.db, "").length, 1);

  h.emitProfiles([{ syncId: "p-default", isDefault: true, readingList: [] }], true, true);
  await flush();

  assert.equal(h.saveCalls.length, 1);
  assert.equal(h.saveCalls[0]?.url, "https://example.com/local-first");
  assert.equal(h.saveCalls[0]?.profileSyncId, "p-default");
  assert.equal(browserDatabaseModule.readReadingListRows(h.db, "").length, 0);
  assert.equal(browserDatabaseModule.readReadingListRows(h.db, "p-default").length, 1);
  h.db.close();
});

test("opening a reading list item in incognito does not mark it read or count telemetry", () => {
  const h = createHarness();
  h.store.addToReadingList("https://example.com/private-open", "Private Open", false);
  h.usages.length = 0;
  h.useTabs.setState({ incognito: true });

  h.store.openReadingListItem("https://example.com/private-open", "Private Open");
  assert.deepEqual(h.opened, [{ url: "https://example.com/private-open", title: "Private Open" }]);
  assert.equal(h.store.useReadingList.getState().items[0]!.readAt, null);
  assert.deepEqual(h.usages, []);
  h.db.close();
});

test("relaunch retries interrupted pendingSave and pendingDelete rows instead of losing user intent", async () => {
  const h = createHarness({ enabled: true, profiles: [{ syncId: "p-1", isDefault: true, readingList: [] }] });
  browserDatabaseModule.upsertReadingListRow(h.db, {
    url: "https://example.com/interrupted-save",
    profileScope: "p-1",
    title: "Interrupted Save",
    addedAt: 100,
    readAt: null,
    syncState: "pendingSave",
  });
  browserDatabaseModule.upsertReadingListRow(h.db, {
    url: "https://example.com/interrupted-delete",
    profileScope: "p-1",
    title: "Interrupted Delete",
    addedAt: 90,
    readAt: null,
    syncState: "pendingDelete",
  });

  h.emitProfiles([{
    syncId: "p-1",
    isDefault: true,
    readingList: [{ url: "https://example.com/interrupted-delete", title: "Interrupted Delete", addedAt: 90, readAt: null }],
  }]);
  await flush();

  assert.equal(h.saveCalls.length, 1);
  assert.equal(h.saveCalls[0]?.url, "https://example.com/interrupted-save");
  assert.equal(h.removeCalls.length, 1);
  assert.equal(h.removeCalls[0]?.url, "https://example.com/interrupted-delete");
  assert.deepEqual(h.store.useReadingList.getState().items.map((item) => item.url), ["https://example.com/interrupted-save"]);
  h.db.close();
});

test("a transient failure in removeReadingListItem keeps the item hidden and retries on the next sync view", async () => {
  let allowDelete = false;
  const h = createHarness({
    enabled: true,
    profiles: [{ syncId: "p-1", isDefault: true, readingList: [{ url: "https://example.com/retry-del", title: "Retry", addedAt: 10, readAt: null }] }],
    removeHandler: async () => allowDelete,
  });

  h.store.loadReadingList();
  assert.equal(h.store.useReadingList.getState().items.length, 1);

  assert.equal(h.store.removeFromReadingList("https://example.com/retry-del"), true);
  await flush();
  assert.equal(h.removeCalls.length, 1);
  assert.equal(h.store.useReadingList.getState().items.length, 0);
  assert.equal(browserDatabaseModule.readReadingListRows(h.db, "p-1")[0]?.syncState, "pendingDelete");

  allowDelete = true;
  h.emitProfiles([{
    syncId: "p-1",
    isDefault: true,
    readingList: [{ url: "https://example.com/retry-del", title: "Retry", addedAt: 10, readAt: null }],
  }]);
  await flush();
  assert.equal(h.removeCalls.length, 2);

  h.emitProfiles([{ syncId: "p-1", isDefault: true, readingList: [] }]);
  assert.equal(browserDatabaseModule.readReadingListRows(h.db, "p-1").length, 0);
  h.db.close();
});
