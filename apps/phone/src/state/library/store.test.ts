import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

test("a history read that fails after entering Incognito does not count usage", async () => {
  const dependency = `data:text/javascript,${encodeURIComponent(`
    export const state = { incognito: false, spaces: { current: null, defaultId: null, known: [] }, counts: [], read: null };
    export const useTabs = { getState: () => state };
    export const history = () => ({ readBefore: () => state.read });
    export const usageCountingWindow = () => (event) => state.counts.push(event);
    export const browserDatabase = () => null;
    export const readPreferences = () => ({});
    export const selectedProfile = () => null;
    export const syncData = () => ({ status: { isSyncing: false } });
    export const downloads = {};
    export const openTab = () => {};
    export const settled = () => {};
    export const dismissSearch = () => {};
    export const openRemote = () => {};
    export const writePreference = () => {};
    export const openNewTab = () => {};
    export const countUsage = () => {};
    export const markFailuresSeen = () => {};
  `)}`;
  const stubbed = new Set([
    "../../platform/downloads", "../browse/store", "../history/store", "../pages/store", "../search/store", "../sync/actions",
    "../store/browserDatabase", "../store/database", "../sync/store", "../tabs/store", "../telemetry/telemetry", "../downloads/outcomes",
  ]);
  const storeUrl = new URL("./store.ts", import.meta.url).href;
  const hook = registerHooks({
    resolve(specifier, context, nextResolve) {
      if (context.parentURL !== storeUrl || !specifier.startsWith(".")) return nextResolve(specifier, context);
      if (stubbed.has(specifier)) return { url: dependency, shortCircuit: true };
      return nextResolve(`${specifier}.ts`, context);
    },
  });
  try {
    const { state } = await import(dependency) as { state: { incognito: boolean; counts: string[]; read: Promise<never> | null } };
    const { closeLibrary, loadHistory, openLibrary, useLibrary } = await import("./store.ts");
    let rejectRead: (error: Error) => void = () => {};
    state.read = new Promise<never>((_, reject) => { rejectRead = reject; });
    openLibrary("history");
    const loading = loadHistory();
    closeLibrary();
    state.incognito = true;
    rejectRead(new Error("read failed"));
    await loading;
    assert.equal(useLibrary.getState().historyFailed, true);
    assert.deepEqual(state.counts, []);
    state.incognito = false;
    await loadHistory();
    assert.deepEqual(state.counts, ["history_load_failures"]);
  } finally {
    hook.deregister();
  }
});
