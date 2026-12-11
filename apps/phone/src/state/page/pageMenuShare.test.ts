import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import type { PageEngineEvent } from "../../platform/pages.ts";
import { dismissToast, showToast, useToasts, watchToastOutcomes } from "../toasts/store.ts";

const PAGE_DIR = dirname(fileURLToPath(import.meta.url));
const ACTIONS_PATH = resolve(PAGE_DIR, "actions.ts");
const PAGE_MENU_WORDS_PATH = resolve(PAGE_DIR, "..", "..", "components", "browsing", "PageMenuWords.tsx");

type StoreState = Record<string, unknown>;

function createStore<T extends StoreState>(initial: T) {
  let state = { ...initial };
  const listeners = new Set<(next: T, prev: T) => void>();
  return {
    getState: () => state,
    setState: (patch: Partial<T> | ((cur: T) => Partial<T>)) => {
      const prev = state;
      const delta = typeof patch === "function" ? patch(prev) : patch;
      state = { ...prev, ...delta };
      for (const listener of listeners) listener(state, prev);
    },
    subscribe: (listener: (next: T, prev: T) => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

function loadActions({
  os,
  sharesWithPrint,
  isPrivate = false,
  myFilters = "",
  applyMyFiltersResult = { isTooLarge: false, skippedCount: 0, ruleCount: 1 },
  evaluateResult,
  pinnedResult = true,
}: {
  os: "ios" | "android";
  sharesWithPrint: boolean;
  isPrivate?: boolean;
  myFilters?: string;
  applyMyFiltersResult?: { isTooLarge: boolean; skippedCount: number; ruleCount: number } | null;
  evaluateResult?: (script: string) => string | null;
  pinnedResult?: boolean | null;
}) {
  const tab = { id: "tab-1", url: "https://example.com/article", title: "Example", isPrivate };
  const pageUiStore = createStore({
    menuOpen: false,
    menuOpening: 0,
    menuPage: "main",
    menuDocked: false,
    titleFeedback: null,
    menuSite: null,
    menuTranslation: null,
    zoomLevels: [0.5, 1, 2],
    translationAsk: null,
    findOpen: false,
    findIsPrivate: false,
    findQuery: "",
    readerTabId: null,
    hidingTabId: null as string | null,
    press: null,
  });
  const tabsStore = createStore({ selectedId: tab.id, tabs: [tab] });
  const pagesStore = createStore({ navigation: { [tab.id]: { url: tab.url, isLoading: false } } });
  const browseStore = createStore({ surface: "browsing" });
  const libraryStore = createStore({ open: false });

  const sharePageCalls: Array<{ pageId: string; url: string; title: string }> = [];
  const shareLinkCalls: Array<{ url: string; title: string }> = [];
  const haptics: string[] = [];
  const appliedFilters: Array<{ text: string; options?: { silent?: boolean } }> = [];
  const evaluatedScripts: string[] = [];
  let reloaded = 0;
  let pageListener: ((event: PageEngineEvent) => void) | undefined;

  const mocks: Record<string, unknown> = {
    "react-native": { Platform: { OS: os } },
    "@ardia/core/src/cleanUrl.ts": { cleanUrl: (u: string) => u, cleanLinkTitle: (t: string, u: string) => t || u },
    "../../platform/blocking": { blocking: { isEnabledForSite: async () => true, setEnabledForSite: async () => undefined, state: async () => ({ myFilters }) } },
    "../media/store": { returnToMediaTab: () => undefined, startMediaSettings: () => undefined, takeMediaEvent: () => undefined, webVideoCount: () => 0 },
    "../app/haptics": { haptic: (kind: string) => haptics.push(kind) },
    "../../platform/downloads": { downloads: {} },
    "../../platform/pages": {
      pages: {
        nightShade: async () => ({ mode: "disabled" }),
        capabilities: async () => ({ pageZoomLevels: [0.5, 1, 2] }),
        translation: async () => null,
        sharesWithPrint: () => sharesWithPrint,
        canPrint: () => true,
        canAddToHomeScreen: () => false,
        canSummarize: () => false,
        hasSystemFind: () => false,
        evaluate: async (_id: string, script: string) => {
          evaluatedScripts.push(script);
          return evaluateResult ? evaluateResult(script) : null;
        },
      },
    },
    "../privacy/pageTrips": { whileAwayForPage: async <T,>(fn: () => Promise<T>) => fn() },
    "../../platform/system": {
      copyLink: async () => undefined,
      openExternal: async () => true,
      preferredLanguage: () => "en",
      shareLink: async (url: string, title: string) => {
        shareLinkCalls.push({ url, title });
      },
      sharePageWithPrint: async (pageId: string, url: string, title: string) => {
        sharePageCalls.push({ pageId, url, title });
        return null;
      },
      syncOffered: () => false,
    },
    "../browse/store": {
      cancelSearch: () => undefined,
      closeArchive: () => undefined,
      closeTabBackToOpeningApp: () => false,
      deckPullCommitted: () => undefined,
      openTab: () => undefined,
      showDeck: () => undefined,
      takeSheetFromSettings: () => undefined,
      useBrowse: browseStore,
    },
    "../search/omnibox": { display: (url: string) => ({ host: new URL(url).host }) },
    "../search/store": { prepareSearch: () => undefined, presentSearch: () => undefined, searchState: () => ({}) },
    "../settings/store": { setPreference: () => undefined },
    "../pages/store": {
      listenToPages: (listener: (event: PageEngineEvent) => void) => {
        pageListener = listener;
        return () => { pageListener = undefined; };
      },
      openPageInBackground: () => undefined,
      pageHandle: () => ({ reload: async () => { reloaded += 1; } }),
      pageIsFullscreen: () => false,
      pageRequest: () => null,
      settled: async <T,>(fn: () => Promise<T>, fallback: T) => {
        try {
          return await fn();
        } catch {
          return fallback;
        }
      },
      storeFind: () => undefined,
      storeFullscreen: () => undefined,
      storeRequest: () => undefined,
      usePages: pagesStore,
    },
    "../tabs/store": {
      closeTabById: () => undefined,
      currentTabs: () => tabsStore.getState(),
      openNewTab: () => undefined,
      toggleTabPinnedById: () => pinnedResult,
      useTabs: tabsStore,
    },
    "../tabs/tabModels": { isSyncableUrl: (u: string) => u.startsWith("http://") || u.startsWith("https://") },
    "../tabs/tabsState": { findTab: (s: { tabs: Array<typeof tab> }, id: string) => s.tabs.find((t) => t.id === id) },
    "./hideItems": {
      addHiddenFilters: (existing: string, host: string, selectors: string[]) => (existing ? `${existing}\n` : "") + selectors.map((s) => `${host}##${s}`).join("\n"),
      pickerCancelScript: () => "cancel",
      pickerDoneScript: () => "done",
      pickerHideSelectedScript: () => "hideSelected",
      pickerNarrowerScript: () => "narrower",
      pickerStartScript: () => "start",
      pickerUndoScript: () => "undo",
      pickerUnhideScript: (selectors: string[]) => `unhide:${selectors.join(",")}`,
      pickerWiderScript: () => "wider",
      removeHiddenFiltersForHost: (text: string, host: string) => {
        const prefix = `${host}##`;
        const lines = text ? text.split("\n") : [];
        const removedSelectors: string[] = [];
        const kept: string[] = [];
        for (const line of lines) {
          if (line.startsWith(prefix)) removedSelectors.push(line.slice(prefix.length));
          else kept.push(line);
        }
        return { text: kept.join("\n"), removedSelectors };
      },
    },
    "./pageMenu": { blockersToast: () => "", searchQuery: () => null, translationAsks: () => false, translationUrl: (u: string) => u },
    "./pagePrompts": { backLayer: () => null, pressPlan: () => null },
    "./pageDownloads": {
      downloadCancelledElsewhere: () => undefined,
      downloadDropped: () => undefined,
      downloadFinished: () => undefined,
      downloadRetryRequested: () => undefined,
      downloadsProgressed: () => undefined,
      downloadStarted: () => undefined,
      watchDownloadSlot: () => undefined,
    },
    "../onboarding/store": { onboardingBack: () => false },
    "../settings/sitePermissions": { refreshSitePermissions: () => undefined },
    "../settings/actions": {
      applyMyFilters: async (text: string, options?: { silent?: boolean }) => {
        appliedFilters.push({ text, options });
        return applyMyFiltersResult;
      },
      refreshSettings: () => undefined,
      useBlocking: createStore({ state: { myFilters } }),
    },
    "../settings/appearance": { notePageDark: () => undefined },
    "../settings/nav": { openSettings: () => undefined, openSettingsPage: () => undefined, popSettings: () => undefined, pushSettings: () => undefined },
    "../sync/actions": { pinToMac: async () => "failed", sendTab: async () => false },
    "./linkCopy": { linkToCopy: (u: string) => u },
    "./store": { pageUi: () => pageUiStore.getState(), usePageUi: pageUiStore },
    "./menuTiming": { endMenuTiming: () => undefined, markMenuPhase: () => undefined, markMenuPressed: () => undefined },
    "./findTiming": { markFindPhase: () => undefined, markFindPressed: () => undefined },
    "../voice/store": { closeVoiceSearch: () => undefined, useVoice: createStore({ open: false }) },
    "../../platform/network": { addOnlineAgainListener: () => () => undefined },
    "../telemetry/telemetry": { countUsage: () => undefined, usageCountingWindow: () => 0 },
    "../../lib/telemetrySchema": { geminiNanoMissingCount: () => undefined, pageSummaryOpenedCount: () => undefined, pageSummarySettledCounts: () => [] },
    "../pageSummary/enabled": { pageSummariesEnabled: () => false, pageSummariesRevision: () => 0, refreshPageSummariesEnabled: () => undefined },
    "../browse/archiveCard": { dismissArchiveCard: () => undefined },
    "../../lib/platformCopy": { copy: () => ({ pinFeedbackInMenu: false, alreadyPinnedToast: "" }) },
    "../../platform/launch": { launchValues: () => ({}) },
    "../sync/store": { syncData: () => ({}) },
    "../library/store": { libraryBack: () => false, useLibrary: libraryStore, closeLibrary: () => undefined },
    "../toasts/store": { showToast },
  };

  const source = readFileSync(ACTIONS_PATH, "utf8");
  const transpiled = ts.transpileModule(source, {
    fileName: ACTIONS_PATH,
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true },
  }).outputText;
  const fallbackRequire = createRequire(ACTIONS_PATH);
  const exportsObj: Record<string, unknown> = {};
  const moduleObj = { exports: exportsObj };
  const customRequire = (specifier: string): unknown => (specifier in mocks ? mocks[specifier] : fallbackRequire(specifier));
  const fn = new Function("exports", "require", "module", "__filename", "__dirname", transpiled);
  fn(exportsObj, customRequire, moduleObj, ACTIONS_PATH, dirname(ACTIONS_PATH));
  return {
    actions: moduleObj.exports as {
      openPageMenu: () => Promise<void>;
      shareCurrentPage: () => void;
      startPageUi: () => void;
      pageMenuPresentation: (event: { phase: "appear" | "disappear" | "release" | "dismiss"; token: number }) => void;
      pageMenuHidden: (token?: number | null) => void;
      shareOverPageMenu?: unknown;
      togglePinCurrentTab: () => void;
      hideSelectedItem: () => void;
      finishHidingItems: () => void;
      showHiddenItems: () => void;
    },
    pageUiStore,
    sharePageCalls,
    shareLinkCalls,
    haptics,
    appliedFilters,
    evaluatedScripts,
    reloads: () => reloaded,
    emitPageEvent: (event: PageEngineEvent) => pageListener?.(event),
    tab,
  };
}

test("two external app launch failures each fire error feedback on the same visible toast", () => {
  const { actions, emitPageEvent, tab } = loadActions({ os: "ios", sharesWithPrint: true });
  actions.startPageUi();
  const feedback: string[] = [];
  const stopFeedback = watchToastOutcomes((event) => feedback.push(event));
  const failure: PageEngineEvent = { name: "page.externalAppMissing", pageId: tab.id, url: "example-app:open" };
  try {
    emitPageEvent(failure);
    const first = useToasts.getState().toast;
    assert.ok(first);
    emitPageEvent(failure);
    assert.equal(useToasts.getState().toast?.id, first.id);
    assert.deepEqual(feedback, ["error", "error"]);
  } finally {
    stopFeedback();
    dismissToast();
  }
});

test("iPhone sharing from the page menu dismisses the menu first, then opens the share sheet once hidden", async () => {
  const { actions, pageUiStore, sharePageCalls, tab } = loadActions({ os: "ios", sharesWithPrint: true });
  assert.equal("shareOverPageMenu" in actions, false);
  const wordsSource = readFileSync(PAGE_MENU_WORDS_PATH, "utf8");
  assert.equal(wordsSource.includes("shareOverPageMenu"), false);

  await actions.openPageMenu();
  const token = pageUiStore.getState().menuOpening as number;
  assert.equal(pageUiStore.getState().menuOpen, true);

  actions.shareCurrentPage();
  assert.equal(pageUiStore.getState().menuOpen, false);
  assert.equal(sharePageCalls.length, 0);

  actions.pageMenuPresentation({ phase: "disappear", token });
  await Promise.resolve();
  assert.deepEqual(sharePageCalls, [{ pageId: tab.id, url: tab.url, title: tab.title }]);
});

test("sharing when the page menu is already closed presents immediately", async () => {
  const { actions, pageUiStore, sharePageCalls, tab } = loadActions({ os: "ios", sharesWithPrint: true });
  assert.equal(pageUiStore.getState().menuOpen, false);

  actions.shareCurrentPage();
  await Promise.resolve();
  assert.deepEqual(sharePageCalls, [{ pageId: tab.id, url: tab.url, title: tab.title }]);
});

test("Android sharing from the page menu dismisses the menu first, then opens the share sheet once hidden", async () => {
  const { actions, pageUiStore, shareLinkCalls, tab } = loadActions({ os: "android", sharesWithPrint: false });
  await actions.openPageMenu();
  const token = pageUiStore.getState().menuOpening as number;
  assert.equal(pageUiStore.getState().menuOpen, true);

  actions.shareCurrentPage();
  assert.equal(pageUiStore.getState().menuOpen, false);
  assert.equal(shareLinkCalls.length, 0);

  actions.pageMenuHidden(token);
  await Promise.resolve();
  assert.deepEqual(shareLinkCalls, [{ url: tab.url, title: tab.title }]);
});

const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

test("togglePinCurrentTab pins and unpins with menu title feedback and haptic", () => {
  const pin = loadActions({ os: "ios", sharesWithPrint: true, pinnedResult: true });
  pin.actions.togglePinCurrentTab();
  assert.equal(pin.pageUiStore.getState().titleFeedback, "Tab Pinned");
  assert.deepEqual(pin.haptics, ["success"]);

  const unpin = loadActions({ os: "ios", sharesWithPrint: true, pinnedResult: false });
  unpin.actions.togglePinCurrentTab();
  assert.equal(unpin.pageUiStore.getState().titleFeedback, "Tab Unpinned");
  assert.deepEqual(unpin.haptics, ["success"]);
});

test("finishHidingItems handles save success, failure, size limit, and private tabs without duplicate haptics", async () => {
  const ok = loadActions({
    os: "ios",
    sharesWithPrint: true,
    evaluateResult: () => JSON.stringify({ hidden: ["#ad-banner"] }),
  });
  ok.pageUiStore.setState({ hidingTabId: ok.tab.id });
  try {
    ok.actions.finishHidingItems();
    await flush();
    assert.deepEqual(ok.appliedFilters, [{ text: "example.com###ad-banner", options: { silent: true } }]);
    assert.deepEqual(ok.haptics, ["success"]);
    assert.equal(useToasts.getState().toast?.title, "Hid 1 Item");
  } finally {
    dismissToast();
  }

  const failed = loadActions({
    os: "ios",
    sharesWithPrint: true,
    applyMyFiltersResult: null,
    evaluateResult: () => JSON.stringify({ hidden: ["#ad-banner"] }),
  });
  failed.pageUiStore.setState({ hidingTabId: failed.tab.id });
  try {
    failed.actions.finishHidingItems();
    await flush();
    assert.deepEqual(failed.haptics, []);
    assert.equal(useToasts.getState().toast?.title, "Couldn’t Save Hidden Items");
    assert.equal(useToasts.getState().toast?.outcome, "error");
  } finally {
    dismissToast();
  }

  const tooLarge = loadActions({
    os: "ios",
    sharesWithPrint: true,
    applyMyFiltersResult: { isTooLarge: true, skippedCount: 0, ruleCount: 0 },
    evaluateResult: () => JSON.stringify({ hidden: ["#ad-banner"] }),
  });
  tooLarge.pageUiStore.setState({ hidingTabId: tooLarge.tab.id });
  try {
    tooLarge.actions.finishHidingItems();
    await flush();
    assert.deepEqual(tooLarge.haptics, []);
    assert.equal(useToasts.getState().toast?.title, "Custom Filter List Is Full");
    assert.equal(useToasts.getState().toast?.outcome, "error");
  } finally {
    dismissToast();
  }

  const priv = loadActions({
    os: "ios",
    sharesWithPrint: true,
    isPrivate: true,
    evaluateResult: () => JSON.stringify({ hidden: ["#ad-banner"] }),
  });
  priv.pageUiStore.setState({ hidingTabId: priv.tab.id });
  try {
    priv.actions.finishHidingItems();
    await flush();
    assert.equal(priv.appliedFilters.length, 0);
    assert.deepEqual(priv.haptics, ["success"]);
    assert.equal(useToasts.getState().toast?.title, "Hid 1 Item");
  } finally {
    dismissToast();
  }
});

test("showHiddenItems aborts without unhiding or reloading when saving filters fails, and reloads on success", async () => {
  const failed = loadActions({
    os: "ios",
    sharesWithPrint: true,
    myFilters: "example.com###ad-banner",
    applyMyFiltersResult: null,
  });
  try {
    failed.actions.showHiddenItems();
    await flush();
    assert.equal(failed.reloads(), 0);
    assert.equal(failed.evaluatedScripts.length, 0);
    assert.equal(useToasts.getState().toast?.title, "Couldn’t Show Hidden Items");
    assert.equal(useToasts.getState().toast?.outcome, "error");
  } finally {
    dismissToast();
  }

  const ok = loadActions({
    os: "ios",
    sharesWithPrint: true,
    myFilters: "example.com###ad-banner",
  });
  try {
    ok.actions.showHiddenItems();
    await flush();
    assert.deepEqual(ok.appliedFilters, [{ text: "", options: { silent: true } }]);
    assert.deepEqual(ok.evaluatedScripts, ["unhide:#ad-banner"]);
    assert.equal(ok.reloads(), 1);
    assert.deepEqual(ok.haptics, ["success"]);
    assert.equal(useToasts.getState().toast?.title, "Showed 1 Hidden Item");
  } finally {
    dismissToast();
  }
});

test("hideSelectedItem surfaces an error toast when the selected element cannot be targeted", async () => {
  const ctx = loadActions({
    os: "ios",
    sharesWithPrint: true,
    evaluateResult: () => JSON.stringify({ selector: null, count: 0, failed: true }),
  });
  ctx.pageUiStore.setState({ hidingTabId: ctx.tab.id });
  try {
    ctx.actions.hideSelectedItem();
    await flush();
    assert.equal(useToasts.getState().toast?.title, "Couldn’t Hide That Item");
    assert.equal(useToasts.getState().toast?.outcome, "error");
  } finally {
    dismissToast();
  }
});
