import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import type { PageEngineEvent } from "../../platform/pages.ts";
import { nextZoomLevel } from "./pageMenu.ts";
import { dismissToast, showToast, useToasts, watchToastOutcomes } from "../toasts/store.ts";
import * as hideItems from "./hideItems.ts";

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
  holdZoom,
  url = "https://example.com/article",
  isPrivate = false,
  myFilters = "",
  blockingStateAvailable = true,
  blockersEnabled = true,
  evaluate,
  onSaveFilters,
}: {
  os: "ios" | "android";
  sharesWithPrint: boolean;
  holdZoom?: Promise<void>;
  url?: string;
  isPrivate?: boolean;
  myFilters?: string;
  blockingStateAvailable?: boolean;
  blockersEnabled?: boolean;
  evaluate?: (pageId: string, script: string) => Promise<string | null>;
  onSaveFilters?: (text: string) => Promise<{ ruleCount: number; skippedCount: number; isTooLarge?: boolean } | null>;
}) {
  const tab = { id: "tab-1", url, title: "Example", isPrivate };
  const pageUiStore = createStore({
    menuOpen: false,
    menuOpening: 0,
    siteSettingsOpening: 0,
    menuPage: "main",
    menuDocked: false,
    titleFeedback: null,
    menuSite: null,
    menuTranslation: null,
    zoomLevels: [0.85, 1, 1.15, 1.25],
    translationAsk: null,
    findOpen: false,
    findIsPrivate: false,
    findQuery: "",
    hidingTabId: null as string | null,
    sessionHidden: {} as Record<string, { url: string; selectors: string[] }>,
    readerTabId: null,
    press: null,
  });
  const tabsStore = createStore({ selectedId: tab.id, tabs: [tab] });
  const pagesStore = createStore({ navigation: { [tab.id]: { url: tab.url, isLoading: false, pageZoom: 1, navigationGeneration: 1 } } });
  const browseStore = createStore({ surface: "browsing" });
  const libraryStore = createStore({ open: false });
  const blockingStore = createStore({ state: blockingStateAvailable ? ({ myFilters } as { myFilters: string } | null) : null });

  const sharePageCalls: Array<{ pageId: string; url: string; title: string }> = [];
  const shareLinkCalls: Array<{ url: string; title: string }> = [];
  const zoomCalls: Array<{ pageId: string; zoom: number; url: string | undefined; generation: number | undefined }> = [];
  const zoomByUrl = new Map<string, number>();
  let nativeGeneration = 1;
  const writeZoom = async (pageId: string, zoom: number, url?: string, generation?: number) => {
    zoomCalls.push({ pageId, zoom, url, generation });
    await holdZoom;
    const current = pagesStore.getState().navigation[pageId]?.url;
    if (!current || (url !== undefined && url !== current) || (generation !== undefined && generation !== nativeGeneration)) return null;
    zoomByUrl.set(current, zoom);
    return zoom;
  };
  const evalCalls: Array<{ pageId: string; script: string }> = [];
  const savedFilters: string[] = [];
  const reloadCalls: string[] = [];
  const usageCounts: string[] = [];
  let pageListener: ((event: PageEngineEvent) => void) | undefined;

  const mocks: Record<string, unknown> = {
    "react-native": { Platform: { OS: os } },
    "@ardia/core/src/cleanUrl.ts": { cleanUrl: (u: string) => u, cleanLinkTitle: (t: string, u: string) => t || u },
    "../../platform/blocking": {
      blocking: {
        isEnabledForSite: async () => blockersEnabled,
        setEnabledForSite: async () => undefined,
        state: async () => {
          if (!blockingStateAvailable) throw new Error("blocking unavailable");
          return blockingStore.getState().state;
        },
      },
    },
    "../media/store": { returnToMediaTab: () => undefined, startMediaSettings: () => undefined, takeMediaEvent: () => undefined, webVideoCount: () => 0 },
    "../app/haptics": { haptic: () => undefined },
    "../../platform/downloads": { downloads: {} },
    "../../platform/pages": {
      pages: {
        nightShade: async () => ({ mode: "disabled" }),
        capabilities: async () => ({ pageZoomLevels: [0.85, 1, 1.15, 1.25] }),
        translation: async () => null,
        sharesWithPrint: () => sharesWithPrint,
        canPrint: () => true,
        canAddToHomeScreen: () => false,
        canSummarize: () => false,
        hasSystemFind: () => false,
        setPageZoom: writeZoom,
        zoomIn: (pageId: string) => writeZoom(pageId, 1.15),
        zoomOut: (pageId: string) => writeZoom(pageId, 1),
        evaluate: async (pageId: string, script: string) => {
          evalCalls.push({ pageId, script });
          return evaluate ? evaluate(pageId, script) : "true";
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
    "../settings/store": { currentPreferences: () => ({ pageMenuActionUses: "" }), setPreference: () => undefined },
    "../pages/store": {
      listenToPages: (listener: (event: PageEngineEvent) => void) => {
        pageListener = listener;
        return () => { pageListener = undefined; };
      },
      openPageInBackground: () => undefined,
      pageHandle: (id: string) => ({
        reload: async () => {
          reloadCalls.push(id);
        },
      }),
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
      useTabs: tabsStore,
    },
    "../tabs/tabModels": { isSyncableUrl: (u: string) => u.startsWith("http://") || u.startsWith("https://") },
    "../tabs/tabsState": { findTab: (s: { tabs: Array<typeof tab> }, id: string) => s.tabs.find((t) => t.id === id) },
    "./hideItems": hideItems,
    "./pageMenu": { nextZoomLevel, blockersToast: () => "", searchQuery: () => null, translationAsks: () => false, translationUrl: (u: string) => u },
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
      refreshSettings: () => undefined,
      useBlocking: blockingStore,
      applyMyFilters: async (text: string) => {
        savedFilters.push(text);
        if (onSaveFilters) {
          const result = await onSaveFilters(text);
          if (result && !result.isTooLarge) blockingStore.setState({ state: { myFilters: text } });
          return result;
        }
        blockingStore.setState({ state: { myFilters: text } });
        return { ruleCount: text ? text.split("\n").length : 0, skippedCount: 0 };
      },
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
    "../telemetry/telemetry": { countUsage: (field: string) => usageCounts.push(field), usageCountingWindow: () => () => undefined },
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
      openSiteSettings: () => void;
      closeMenuSubpageFromNative: (token: number) => void;
      closePageMenu: () => void;
      resetSiteZoom: typeof import("./actions.ts").resetSiteZoom;
      stepSiteZoom: typeof import("./actions.ts").stepSiteZoom;
      zoomIn: () => void;
      zoomOut: () => void;
      pageMenuPresentation: (event: { phase: "appear" | "disappear" | "release" | "dismiss"; token: number }) => void;
      pageMenuHidden: (token?: number | null) => void;
      shareOverPageMenu?: unknown;
      startHidingItems: () => void;
      hideSelectedItem: () => void;
      widenHiddenSelection: () => void;
      narrowHiddenSelection: () => void;
      undoHiddenItem: () => void;
      finishHidingItems: () => void;
      cancelHidingItems: () => void;
      showHiddenItems: () => void;
    },
    pageUiStore,
    pagesStore,
    blockingStore,
    sharePageCalls,
    shareLinkCalls,
    zoomCalls,
    zoomByUrl,
    navigate: (url: string, isLoading = false) => {
      nativeGeneration++;
      pagesStore.setState({ navigation: { [tab.id]: { url, isLoading, pageZoom: zoomByUrl.get(url) ?? 1, navigationGeneration: nativeGeneration } } });
    },
    startUnreportedReload: () => { nativeGeneration++; },
    currentZoomContext: () => {
      const actions = moduleObj.exports as typeof import("./actions.ts");
      const navigation = pagesStore.getState().navigation[tab.id];
      const context = actions.siteSettingsZoomContext(tab.id, pageUiStore.getState().siteSettingsOpening, navigation);
      assert.ok(context);
      return context;
    },
    evalCalls,
    savedFilters,
    reloadCalls,
    usageCounts,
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

function holdZoomWrites() {
  let release = () => {};
  const promise = new Promise<void>((resolve) => { release = resolve; });
  return { promise, release };
}

test("two queued zoom presses on site A leave site B's saved zoom alone", async () => {
  const hold = holdZoomWrites();
  const { actions, navigate, tab, zoomCalls, zoomByUrl } = loadActions({ os: "ios", sharesWithPrint: true, holdZoom: hold.promise });
  const siteB = "https://other.example/";
  await actions.openPageMenu();
  actions.openSiteSettings();
  zoomByUrl.set(siteB, 0.85);

  actions.zoomIn();
  actions.zoomIn();
  await Promise.resolve();
  assert.deepEqual(zoomCalls, [{ pageId: tab.id, zoom: 1.15, url: tab.url, generation: 1 }]);
  navigate(siteB);
  hold.release();
  await new Promise<void>((resolve) => setImmediate(resolve));

  assert.equal(zoomCalls.length, 1);
  assert.equal(zoomByUrl.get(siteB), 0.85);
});

test("plus then minus before JS sees any new zoom sends both steps", async () => {
  const hold = holdZoomWrites();
  const { actions, currentZoomContext, tab, zoomCalls, zoomByUrl } = loadActions({ os: "ios", sharesWithPrint: true, holdZoom: hold.promise });
  await actions.openPageMenu();
  actions.openSiteSettings();
  const context = currentZoomContext();
  actions.stepSiteZoom(1, context);
  actions.stepSiteZoom(-1, context);
  await Promise.resolve();
  hold.release();
  await new Promise<void>((resolve) => setImmediate(resolve));

  assert.deepEqual(zoomCalls.map(({ zoom }) => zoom), [1.15, 1]);
  assert.equal(zoomByUrl.get(tab.url), 1);
});

test("a delayed native zoom tap cannot target the next site even if Site Settings reopens", async () => {
  const { actions, currentZoomContext, navigate, zoomCalls, zoomByUrl } = loadActions({ os: "ios", sharesWithPrint: true });
  const siteB = "https://other.example/";
  await actions.openPageMenu();
  actions.openSiteSettings();
  const siteAContext = currentZoomContext();
  zoomByUrl.set(siteB, 0.85);
  navigate(siteB);
  actions.stepSiteZoom(1, siteAContext);
  actions.openSiteSettings();
  actions.stepSiteZoom(1, siteAContext);
  await new Promise<void>((resolve) => setImmediate(resolve));
  assert.deepEqual(zoomCalls, []);
  assert.equal(zoomByUrl.get(siteB), 0.85);

  actions.stepSiteZoom(1, currentZoomContext());
  await new Promise<void>((resolve) => setImmediate(resolve));
  assert.equal(zoomByUrl.get(siteB), 1);
});

test("a delayed Reset Zoom tap leaves the next site's saved zoom intact", async () => {
  const { actions, currentZoomContext, navigate, pageUiStore, zoomCalls, zoomByUrl } = loadActions({ os: "ios", sharesWithPrint: true });
  const siteB = "https://other.example/";
  await actions.openPageMenu();
  actions.openSiteSettings();
  const siteAContext = currentZoomContext();

  zoomByUrl.set(siteB, 1.5);
  navigate(siteB);
  assert.equal(pageUiStore.getState().menuPage, "main");
  actions.resetSiteZoom(siteAContext);
  await new Promise<void>((resolve) => setImmediate(resolve));

  assert.deepEqual(zoomCalls, []);
  assert.equal(zoomByUrl.get(siteB), 1.5);
});

test("native zoom receives the generation before an unreported same-URL reload", async () => {
  const hold = holdZoomWrites();
  const { actions, currentZoomContext, startUnreportedReload, tab, zoomCalls, zoomByUrl } = loadActions({ os: "ios", sharesWithPrint: true, holdZoom: hold.promise });
  await actions.openPageMenu();
  actions.openSiteSettings();
  zoomByUrl.set(tab.url, 1);

  actions.stepSiteZoom(1, currentZoomContext());
  await Promise.resolve();
  assert.deepEqual(zoomCalls, [{ pageId: tab.id, zoom: 1.15, url: tab.url, generation: 1 }]);
  startUnreportedReload();
  hold.release();
  await new Promise<void>((resolve) => setImmediate(resolve));

  assert.equal(zoomByUrl.get(tab.url), 1);
});

test("same-tab URL changes pop Site Settings as soon as the new URL is reported", async () => {
  const { actions, navigate, pageUiStore } = loadActions({ os: "ios", sharesWithPrint: true });
  await actions.openPageMenu();
  actions.openSiteSettings();
  assert.equal(pageUiStore.getState().menuPage, "siteSettings");

  navigate("https://other.example/", true);

  assert.equal(pageUiStore.getState().menuPage, "main");
  assert.equal(pageUiStore.getState().menuOpen, true);
});

test("a native pop from the previous presentation leaves reopened Site Settings in place", async () => {
  const { actions, pageUiStore } = loadActions({ os: "ios", sharesWithPrint: true });
  await actions.openPageMenu();
  actions.openSiteSettings();
  const previous = pageUiStore.getState().menuOpening;
  actions.closePageMenu();

  await actions.openPageMenu();
  actions.openSiteSettings();
  actions.closeMenuSubpageFromNative(previous);
  assert.equal(pageUiStore.getState().menuPage, "siteSettings");
  actions.closeMenuSubpageFromNative(pageUiStore.getState().menuOpening);
  assert.equal(pageUiStore.getState().menuPage, "main");
});

test("Content Blockers adds the count to the switch label and preserves its native value", () => {
  const words = readFileSync(PAGE_MENU_WORDS_PATH, "utf8");
  assert.ok(words.includes('label={detail ? `${title}, Blocked ${detail}` : title}'));
  assert.doesNotMatch(words, /accessibilityValue/);
});

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

test("hiding items on a non-default-port URL persists under the canonical hostname and reloads on show", async () => {
  const ctx = loadActions({
    os: "ios",
    sharesWithPrint: true,
    url: "https://example.com:8443/article",
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: [".banner"] });
      return "true";
    },
  });
  try {
    await ctx.actions.openPageMenu();
    const token = ctx.pageUiStore.getState().menuOpening as number;
    ctx.actions.startHidingItems();
    ctx.actions.pageMenuPresentation({ phase: "disappear", token });
    await flush();
    assert.equal(ctx.pageUiStore.getState().hidingTabId, ctx.tab.id);

    ctx.actions.finishHidingItems();
    await flush();
    assert.equal(ctx.pageUiStore.getState().hidingTabId, null);
    assert.deepEqual(ctx.savedFilters, [hideItems.addHiddenFilters("", "example.com", [".banner"]).text]);
    assert.equal(useToasts.getState().toast?.title, "Hid 1 Item");

    ctx.actions.showHiddenItems();
    await flush();
    assert.equal(ctx.savedFilters.at(-1), "");
    assert.deepEqual(ctx.reloadCalls, [ctx.tab.id]);
    assert.equal(useToasts.getState().toast?.title, "Showed 1 Hidden Item");
  } finally {
    dismissToast();
  }
});

test("finishHidingItems rejects invalid picker selectors instead of falsely reporting success", async () => {
  const ctx = loadActions({
    os: "android",
    sharesWithPrint: false,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: ["a".repeat(2000)] });
      return "true";
    },
  });
  try {
    ctx.actions.startHidingItems();
    await flush();
    ctx.actions.finishHidingItems();
    await flush();
    assert.deepEqual(ctx.savedFilters, []);
    assert.equal(useToasts.getState().toast?.title, "Couldn’t Save Hidden Items");
  } finally {
    dismissToast();
  }
});

test("showHiddenItems skips DOM unhide and reload if the tab navigates away while saving", async () => {
  let releaseSave!: () => void;
  const ctx = loadActions({
    os: "android",
    sharesWithPrint: false,
    myFilters: hideItems.addHiddenFilters("", "example.com", [".banner"]).text,
    onSaveFilters: async () => {
      await new Promise<void>((resolve) => {
        releaseSave = resolve;
      });
      return { ruleCount: 0, skippedCount: 0 };
    },
  });
  try {
    ctx.actions.showHiddenItems();
    await flush();
    ctx.pagesStore.setState({ navigation: { [ctx.tab.id]: { url: "https://other.test/page", isLoading: false, pageZoom: 1, navigationGeneration: 2 } } });
    releaseSave();
    await flush();
    assert.equal(ctx.savedFilters.at(-1), "");
    assert.deepEqual(ctx.evalCalls, []);
    assert.deepEqual(ctx.reloadCalls, []);
  } finally {
    dismissToast();
  }
});

test("a same-URL reload cancels active hide-items mode", async () => {
  const ctx = loadActions({ os: "ios", sharesWithPrint: true });
  ctx.actions.startHidingItems();
  await flush();
  assert.equal(ctx.pageUiStore.getState().hidingTabId, ctx.tab.id);

  ctx.pagesStore.setState({ navigation: { [ctx.tab.id]: { url: ctx.tab.url, isLoading: true, pageZoom: 1, navigationGeneration: 2 } } });
  await flush();
  assert.equal(ctx.pageUiStore.getState().hidingTabId, null);
  assert.ok(ctx.evalCalls.some((call) => call.script.endsWith(".cancel()")));
});

test("private tabs hide items for the session without persisting to myFilters and can restore them", async () => {
  const ctx = loadActions({
    os: "ios",
    sharesWithPrint: true,
    isPrivate: true,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: [".banner"] });
      return "true";
    },
  });
  try {
    ctx.actions.startHidingItems();
    await flush();
    ctx.actions.finishHidingItems();
    await flush();
    assert.deepEqual(ctx.savedFilters, []);
    assert.deepEqual(ctx.usageCounts, []);
    assert.deepEqual(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], { url: ctx.tab.url, selectors: [".banner"] });
    assert.equal(useToasts.getState().toast?.title, "Hid 1 Item");

    ctx.pagesStore.setState({ navigation: { [ctx.tab.id]: { url: `${ctx.tab.url}#section-2`, isLoading: false, pageZoom: 1, navigationGeneration: 1 } } });
    assert.deepEqual(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], { url: ctx.tab.url, selectors: [".banner"] });

    ctx.actions.showHiddenItems();
    await flush();
    assert.deepEqual(ctx.savedFilters, []);
    assert.deepEqual(ctx.usageCounts, []);
    assert.equal(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], undefined);
    assert.equal(useToasts.getState().toast?.title, "Showed 1 Hidden Item");
  } finally {
    dismissToast();
  }
});

test("finishHidingItems refuses to overwrite My Filters when blocking state and cache are unavailable", async () => {
  const ctx = loadActions({
    os: "android",
    sharesWithPrint: false,
    blockingStateAvailable: false,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: [".banner"] });
      return "true";
    },
  });
  try {
    ctx.actions.startHidingItems();
    await flush();
    ctx.actions.finishHidingItems();
    await flush();
    assert.deepEqual(ctx.savedFilters, []);
    assert.equal(useToasts.getState().toast?.title, "Couldn’t Save Hidden Items");
    assert.deepEqual(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], { url: ctx.tab.url, selectors: [".banner"] });
    assert.ok(ctx.usageCounts.includes("hide_items_failed"));

    ctx.actions.showHiddenItems();
    await flush();
    assert.equal(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], undefined);
    assert.equal(useToasts.getState().toast?.title, "Showed 1 Hidden Item");
  } finally {
    dismissToast();
  }
});

test("failed Done or Cancel evaluation keeps the picker bar recoverable on the active document", async () => {
  const ctx = loadActions({
    os: "ios",
    sharesWithPrint: true,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()") || script.endsWith(".cancel()")) return null;
      return "true";
    },
  });
  try {
    ctx.actions.startHidingItems();
    await flush();
    assert.equal(ctx.pageUiStore.getState().hidingTabId, ctx.tab.id);

    ctx.actions.finishHidingItems();
    await flush();
    assert.equal(ctx.pageUiStore.getState().hidingTabId, ctx.tab.id);
    assert.equal(useToasts.getState().toast?.title, "Couldn’t Save Hidden Items");

    ctx.actions.cancelHidingItems();
    await flush();
    assert.equal(ctx.pageUiStore.getState().hidingTabId, ctx.tab.id);
    assert.equal(useToasts.getState().toast?.title, "Couldn’t Cancel Hiding Items");
  } finally {
    dismissToast();
  }
});

test("unsupported hosts disclose temporary hides and disabled blockers warn that reload won’t keep hides", async () => {
  const localCtx = loadActions({
    os: "ios",
    sharesWithPrint: true,
    url: "http://localhost:3000/page",
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: [".banner"] });
      return "true";
    },
  });
  try {
    localCtx.actions.startHidingItems();
    await flush();
    localCtx.actions.finishHidingItems();
    await flush();
    assert.deepEqual(localCtx.savedFilters, []);
    assert.equal(useToasts.getState().toast?.title, "Hid 1 Item");
    assert.equal(useToasts.getState().toast?.detail, "Won’t stay hidden after reload");
    assert.deepEqual(localCtx.pageUiStore.getState().sessionHidden[localCtx.tab.id], { url: "http://localhost:3000/page", selectors: [".banner"] });
  } finally {
    dismissToast();
  }

  const offCtx = loadActions({
    os: "android",
    sharesWithPrint: false,
    blockersEnabled: false,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: [".banner"] });
      return "true";
    },
  });
  try {
    offCtx.actions.startHidingItems();
    await flush();
    offCtx.actions.finishHidingItems();
    await flush();
    assert.deepEqual(offCtx.savedFilters, [hideItems.addHiddenFilters("", "example.com", [".banner"]).text]);
    assert.equal(useToasts.getState().toast?.title, "Hid 1 Item");
    assert.equal(useToasts.getState().toast?.detail, "Turn on Content Blockers to keep hidden after reload");
    assert.deepEqual(offCtx.usageCounts, ["hide_items_opened", "hide_items_saved"]);
  } finally {
    dismissToast();
  }
});

test("overlapping finishHidingItems and showHiddenItems serialize My Filters edits and allow reopening picker during save", async () => {
  let releaseFirstSave!: () => void;
  let saveCalls = 0;
  const ctx = loadActions({
    os: "android",
    sharesWithPrint: false,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: [".banner"] });
      if (script.endsWith(".cancel()")) return JSON.stringify({ cancelled: true });
      return "true";
    },
    onSaveFilters: async () => {
      saveCalls++;
      if (saveCalls === 1) {
        await new Promise<void>((resolve) => {
          releaseFirstSave = resolve;
        });
      }
      return { ruleCount: 1, skippedCount: 0 };
    },
  });
  try {
    ctx.actions.startHidingItems();
    await flush();
    ctx.actions.finishHidingItems();
    await flush();
    assert.equal(ctx.pageUiStore.getState().hidingTabId, null);

    ctx.actions.startHidingItems();
    await flush();
    assert.equal(ctx.pageUiStore.getState().hidingTabId, ctx.tab.id);
    ctx.actions.cancelHidingItems();
    await flush();
    assert.equal(ctx.pageUiStore.getState().hidingTabId, null);

    ctx.actions.showHiddenItems();
    await flush();
    assert.equal(saveCalls, 1);
    releaseFirstSave();
    await flush();
    await flush();
    assert.equal(saveCalls, 2);
    assert.equal(ctx.savedFilters.at(-1), "");
  } finally {
    dismissToast();
  }
});

test("session-only restore on a regular host retains selectors if DOM unhide fails", async () => {
  const ctx = loadActions({
    os: "ios",
    sharesWithPrint: true,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: [".banner"] });
      if (script.includes(".unhide(")) return null;
      return "true";
    },
    onSaveFilters: async () => null,
  });
  try {
    ctx.actions.startHidingItems();
    await flush();
    ctx.actions.finishHidingItems();
    await flush();
    assert.deepEqual(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], { url: ctx.tab.url, selectors: [".banner"] });

    ctx.actions.showHiddenItems();
    await flush();
    assert.deepEqual(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], { url: ctx.tab.url, selectors: [".banner"] });
    assert.equal(useToasts.getState().toast?.title, "Couldn’t Show Hidden Items");
  } finally {
    dismissToast();
  }
});

test("hiding a selector matching an authored rule records session restore without modifying the authored rule", async () => {
  const unhidCalls: string[] = [];
  const ctx = loadActions({
    os: "android",
    sharesWithPrint: false,
    myFilters: "example.com###banner",
    blockersEnabled: false,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: ["#banner"] });
      if (script.includes(".unhide(")) unhidCalls.push(script);
      return "true";
    },
  });
  try {
    ctx.actions.startHidingItems();
    await flush();
    ctx.actions.finishHidingItems();
    await flush();
    assert.deepEqual(ctx.savedFilters, []);
    assert.deepEqual(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], { url: ctx.tab.url, selectors: ["#banner"] });

    ctx.actions.showHiddenItems();
    await flush();
    assert.equal(unhidCalls.length, 1);
    assert.equal(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], undefined);
    assert.deepEqual(ctx.savedFilters, []);
  } finally {
    dismissToast();
  }
});

test("delayed hide failure or restore from a previous page never overwrites or clears the current page session record", async () => {
  let releaseOldSave!: () => void;
  let saveCalls = 0;
  const ctx = loadActions({
    os: "ios",
    sharesWithPrint: true,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: [saveCalls === 0 ? ".old" : ".local"] });
      return "true";
    },
    onSaveFilters: async () => {
      saveCalls++;
      if (saveCalls === 1) {
        await new Promise<void>((resolve) => {
          releaseOldSave = resolve;
        });
        return null;
      }
      return { ruleCount: 0, skippedCount: 0 };
    },
  });
  try {
    ctx.actions.startHidingItems();
    await flush();
    ctx.actions.finishHidingItems();
    await flush();

    ctx.navigate("http://localhost:3000/next");
    ctx.actions.startHidingItems();
    await flush();
    ctx.actions.finishHidingItems();
    await flush();
    assert.deepEqual(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], { url: "http://localhost:3000/next", selectors: [".local"] });

    releaseOldSave();
    await flush();
    await flush();
    assert.deepEqual(ctx.pageUiStore.getState().sessionHidden[ctx.tab.id], { url: "http://localhost:3000/next", selectors: [".local"] });
  } finally {
    dismissToast();
  }

  let releaseOldRestore!: () => void;
  const restoreCtx = loadActions({
    os: "ios",
    sharesWithPrint: true,
    myFilters: hideItems.addHiddenFilters("", "example.com", [".old"]).text,
    evaluate: async (_id, script) => {
      if (script.endsWith(".done()")) return JSON.stringify({ hidden: [".local"] });
      return "true";
    },
    onSaveFilters: async () => {
      await new Promise<void>((resolve) => {
        releaseOldRestore = resolve;
      });
      return { ruleCount: 0, skippedCount: 0 };
    },
  });
  try {
    restoreCtx.actions.showHiddenItems();
    await flush();

    restoreCtx.navigate("http://localhost:3000/next");
    restoreCtx.actions.startHidingItems();
    await flush();
    restoreCtx.actions.finishHidingItems();
    await flush();
    assert.deepEqual(restoreCtx.pageUiStore.getState().sessionHidden[restoreCtx.tab.id], { url: "http://localhost:3000/next", selectors: [".local"] });

    releaseOldRestore();
    await flush();
    await flush();
    assert.deepEqual(restoreCtx.pageUiStore.getState().sessionHidden[restoreCtx.tab.id], { url: "http://localhost:3000/next", selectors: [".local"] });
  } finally {
    dismissToast();
  }
});
