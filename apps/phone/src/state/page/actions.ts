import { countVideoAssistant } from "../telemetry/videoAssistant.ts";
import { blocking } from "../../platform/blocking";
import { returnToMediaTab, startMediaSettings, takeMediaEvent, webVideoCount } from "../media/store";
import { downloads, type DownloadEvent } from "../../platform/downloads";
import { pages, type PageEngineEvent, type PageRequestAnswer } from "../../platform/pages";
import { whileAwayForPage } from "../privacy/pageTrips";

export type { ReadableContent } from "../../platform/pages";
import { cleanLinkTitle, cleanUrl } from "@ardia/core/src/cleanUrl.ts";
import { haptic } from "../app/haptics";
import { copyLink, openExternal, preferredLanguage, shareLink, sharePageWithPrint } from "../../platform/system";
import { cancelSearch, closeArchive, closeTabBackToOpeningApp, deckPullCommitted, openTab, showDeck, takeSheetFromSettings, useBrowse } from "../browse/store";
import { display } from "../search/omnibox";
import { prepareSearch, presentSearch, searchState } from "../search/store";
import { currentPreferences, setPreference } from "../settings/store";
import { Platform } from "react-native";
import { listenToPages, openPageInBackground, pageHandle, pageIsFullscreen, pageRequest, settled, storeFind, storeFullscreen, storeRequest, usePages } from "../pages/store";
import { closeTabById, currentTabs, openNewTab, useTabs } from "../tabs/store";
import { isSyncableUrl, type BrowserTab } from "../tabs/tabModels";
import { findTab } from "../tabs/tabsState";
import {
  addHiddenFilters,
  hiddenSelectorsForHost,
  maxSelectorLengthForHost,
  pickerCancelScript,
  pickerDoneScript,
  pickerHideSelectedScript,
  pickerNarrowerScript,
  pickerStartScript,
  pickerUndoScript,
  pickerUnhideScript,
  pickerWiderScript,
  removeHiddenFiltersForHost,
  stripFragment,
  urlHostname,
  type PickerCancelResult,
  type PickerDoneResult,
  type PickerHideResult,
  type PickerSelectionResult,
} from "./hideItems";
import { blockersToast, nextZoomLevel, searchQuery, translationAsks, translationUrl, type NightShadeMode } from "./pageMenu";
import { backLayer, pressPlan, type PressAction, type Request } from "./pagePrompts";
import { downloadCancelledElsewhere, downloadDropped, downloadFinished, downloadRetryRequested, downloadsProgressed, downloadStarted, watchDownloadSlot } from "./pageDownloads";
import { onboardingBack } from "../onboarding/store";
import { refreshSitePermissions } from "../settings/sitePermissions";
import { applyMyFilters, refreshSettings, useBlocking } from "../settings/actions";
import { notePageDark } from "../settings/appearance";
import { openSettings, popSettings } from "../settings/nav";
import { pinToMac, sendTab } from "../sync/actions";
import type { SyncedDevice } from "../../platform/sync";
import { linkToCopy } from "./linkCopy";
import { countMenuActionUse, MENU_ACTIONS, menuActionOrder, type MenuActionId } from "./menuActionOrder.ts";
import { pageUi, usePageUi, type MenuSite, type MenuTranslation, type Press, type TranslationAsk } from "./store";
import { endMenuTiming, markMenuPhase, markMenuPressed } from "./menuTiming";
import { markFindPhase, markFindPressed } from "./findTiming";
import { closeVoiceSearch, useVoice } from "../voice/store";
import { addOnlineAgainListener } from "../../platform/network";
import { countUsage, usageCountingWindow } from "../telemetry/telemetry";
import { geminiNanoMissingCount, pageSummaryOpenedCount, pageSummarySettledCounts } from "../../lib/telemetrySchema";
import { pageSummariesEnabled, pageSummariesRevision, refreshPageSummariesEnabled } from "../pageSummary/enabled";
import { dismissArchiveCard } from "../browse/archiveCard";
import { copy } from "../../lib/platformCopy";
import { launchValues } from "../../platform/launch";
import { syncData } from "../sync/store";
import { libraryBack } from "../library/store";
import { showToast } from "../toasts/store";
import { syncOffered } from "../../platform/system";

const TITLE_FEEDBACK_MS = 1000;
const NO_APP_FOR_LINK = "No App Can Open This Link";
const HOME_SCREEN_REFUSED = "Your Home screen can’t add this page";

const quietly = (call: () => Promise<unknown>) => void settled(call, undefined);

const selectedId = () => currentTabs().selectedId;
const selectedTab = () => {
  const id = selectedId();
  return id ? findTab(currentTabs(), id) ?? null : null;
};
const hostOf = (url: string | null) => (url ? display(url).host || null : null);

type MenuOpening = { id: number; tabId: string; host: string | null; url: string; isPrivate: boolean };
type MenuDocument = { opening: number; tabId: string; url: string };
type AfterMenu = MenuDocument & { run: () => void };

let openings = 0;
let opening: MenuOpening | null = null;
let afterMenu: AfterMenu | null = null;

const knownSites = new Map<string, MenuSite>();
const siteRevisions = new Map<string, number>();
let preparedSite: string | null = null;
let preparedOpenInAppUrl: string | null = null;

const sameSite = (a: MenuSite | null, b: MenuSite) => a !== null && a.host === b.host && a.isPrivate === b.isPrivate && a.nightShade === b.nightShade && a.blockersEnabled === b.blockersEnabled;
const sameTranslation = (a: MenuTranslation | null, b: MenuTranslation) => a !== null && a.languageName === b.languageName && a.confirmed === b.confirmed;
const sameLevels = (a: readonly number[], b: readonly number[]) => a.length === b.length && a.every((level, index) => level === b[index]);
const tabUrl = (tab: BrowserTab) => usePages.getState().navigation[tab.id]?.url ?? tab.url;
const siteKey = (host: string, isPrivate: boolean) => `${isPrivate ? "private" : "regular"} ${host}`;

function bumpSite(host: string | null, isPrivate: boolean): number {
  if (!host) return 0;
  const key = siteKey(host, isPrivate);
  const next = (siteRevisions.get(key) ?? 0) + 1;
  siteRevisions.set(key, next);
  return next;
}

const siteRevision = (host: string | null, isPrivate: boolean) => (host ? (siteRevisions.get(siteKey(host, isPrivate)) ?? 0) : 0);

type SiteRead = { site: MenuSite; revision: number };

const READ_FAILED = Symbol("site read failed");

async function readMenuSite(url: string, host: string | null, isPrivate: boolean): Promise<SiteRead | null> {
  const revision = bumpSite(host, isPrivate);
  const defaults = nightShadeDefaults;
  const [shade, blockers] = await Promise.all([
    settled<Awaited<ReturnType<typeof pages.nightShade>> | typeof READ_FAILED>(() => pages.nightShade(host, isPrivate), READ_FAILED),
    settled<boolean | typeof READ_FAILED>(() => blocking.isEnabledForSite(url, isPrivate), READ_FAILED),
  ]);
  if (shade === READ_FAILED || blockers === READ_FAILED || siteRevision(host, isPrivate) !== revision || defaults !== nightShadeDefaults) return null;
  const site: MenuSite = { host, isPrivate, nightShade: shade?.mode ?? "disabled", blockersEnabled: blockers };
  if (!isPrivate && host) knownSites.set(host, site);
  return { site, revision };
}

const readIsCurrent = (read: SiteRead) => siteRevision(read.site.host, read.site.isPrivate) === read.revision;

function publishSite(read: SiteRead | null) {
  if (!read || !readIsCurrent(read)) return;
  const { site } = read;
  const now = opening;
  const tab = selectedTab();
  if (!tab || tab.isPrivate !== site.isPrivate) return;
  if (pageUi().menuOpen ? !now || now.tabId !== tab.id || now.host !== site.host || !showsHost(now.tabId, site.host) : !showsHost(tab.id, site.host)) return;
  if (!sameSite(pageUi().menuSite, site)) usePageUi.setState({ menuSite: site });
}

function readOpeningSite(forOpening: MenuOpening, url: string) {
  return readMenuSite(url, forOpening.host, forOpening.isPrivate).then(publishSite);
}

async function readOpenInApp(tabId: string, url: string) {
  const canOpen = isSyncableUrl(url) ? await settled(() => pages.canOpenInApp(url), false) : false;
  const tab = selectedTab();
  if (!tab || tab.id !== tabId || tabUrl(tab) !== url) return;
  const next = canOpen ? url : null;
  if (pageUi().menuOpenInAppUrl !== next) usePageUi.setState({ menuOpenInAppUrl: next });
}

function followOpenMenuHost() {
  const now = opening;
  const tab = selectedTab();
  if (!now || !pageUi().menuOpen || !tab || tab.id !== now.tabId) return;
  const url = tabUrl(tab);
  const host = hostOf(url);
  if (url === now.url && host === now.host) return;
  const moved: MenuOpening = { ...now, host, url };
  opening = moved;
  if (url !== now.url) void readOpenInApp(tab.id, url).catch(() => undefined);
  if (host !== now.host) void readOpeningSite(moved, url).catch(() => undefined);
}

function writeSite(site: MenuSite): number {
  const revision = bumpSite(site.host, site.isPrivate);
  if (!site.isPrivate && site.host) knownSites.set(site.host, site);
  return revision;
}

function siteWriteFailed(site: MenuSite, revision: number, url: string) {
  if (siteRevision(site.host, site.isPrivate) !== revision) return;
  if (site.host && knownSites.get(site.host) === site) knownSites.delete(site.host);
  void readMenuSite(url, site.host, site.isPrivate).then(publishSite, () => undefined);
}

function showsHost(tabId: string, host: string | null) {
  const tab = selectedTab();
  return tab !== null && tab.id === tabId && hostOf(tabUrl(tab)) === host;
}

function showsDocument(document: MenuDocument) {
  const tab = selectedTab();
  return tab !== null && tab.id === document.tabId && tabUrl(tab) === document.url;
}

function currentDocument(): MenuDocument | null {
  const tab = selectedTab();
  if (!tab || !opening || opening.tabId !== tab.id) return null;
  return { opening: opening.id, tabId: tab.id, url: tabUrl(tab) };
}

export function preparePageMenu() {
  if (pageUi().menuOpen) return;
  const tab = selectedTab();
  if (!tab || tab.isPrivate) return;
  const navigation = usePages.getState().navigation[tab.id];
  if (!navigation || navigation.isLoading) return;
  const url = navigation.url ?? tab.url;
  const host = hostOf(url);
  if (preparedOpenInAppUrl !== url) {
    preparedOpenInAppUrl = url;
    void readOpenInApp(tab.id, url).catch(() => undefined);
  }
  if (!host || preparedSite === host) return;
  preparedSite = host;
  void readMenuSite(url, host, false).then(publishSite, () => undefined);
}

export const openPageMenu = () => showPageMenu(false);

async function showPageMenu(menuDocked: boolean) {
  const tab = selectedTab();
  if (!tab) return;
  markMenuPressed();
  afterMenu = null;
  const url = tabUrl(tab);
  const host = hostOf(url);
  const thisOpening: MenuOpening = { id: ++openings, tabId: tab.id, host, url, isPrivate: tab.isPrivate };
  opening = thisOpening;
  const shown = pageUi().menuSite;
  const known = tab.isPrivate || !host ? null : (knownSites.get(host) ?? null);
  const startSite = known && sameSite(shown, known) ? shown : known;
  const startOpenInApp = pageUi().menuOpenInAppUrl === url ? url : null;
  const startOrder = tab.isPrivate ? MENU_ACTIONS : menuActionOrder(currentPreferences().pageMenuActionUses);
  usePageUi.setState({ menuOpen: true, menuOpening: thisOpening.id, menuPage: "main", menuActionOrder: startOrder, menuDocked, titleFeedback: null, menuSite: startSite, menuOpenInAppUrl: startOpenInApp, translationAsk: null });
  markMenuPhase("open");
  if (menuDocked && !tab.isPrivate) countUsage("site_settings_sheet_opened");
  const [, , capabilities, translation, blockingState] = await Promise.all([
    readOpeningSite(thisOpening, url),
    readOpenInApp(tab.id, url),
    settled(async () => pages.capabilities(), null),
    settled(() => pages.translation(), null),
    useBlocking?.getState?.().state === null && typeof blocking.state === "function" ? settled(() => blocking.state(), null) : Promise.resolve(null),
  ]);
  if (blockingState && useBlocking?.setState) useBlocking.setState({ state: blockingState });
  if (!tab.isPrivate) {
    preparedSite = host;
    preparedOpenInAppUrl = url;
  }
  if (opening?.id !== thisOpening.id || !showsHost(tab.id, opening.host)) return;
  const ui = pageUi();
  const levels = capabilities?.pageZoomLevels;
  const menuTranslation = translation && !sameTranslation(ui.menuTranslation, translation) ? { languageName: translation.languageName, confirmed: translation.confirmed } : ui.menuTranslation;
  const zoomLevels = levels && !sameLevels(levels, ui.zoomLevels) ? levels : ui.zoomLevels;
  if (menuTranslation !== ui.menuTranslation || zoomLevels !== ui.zoomLevels) usePageUi.setState({ menuTranslation, zoomLevels });
}

function menuSiteTarget() {
  const now = opening;
  const site = pageUi().menuSite;
  const tab = selectedTab();
  if (!now || !site?.host || !tab || tab.id !== now.tabId || site.host !== now.host || site.isPrivate !== tab.isPrivate || !showsHost(tab.id, site.host)) return null;
  return { tab, site, host: site.host, url: tabUrl(tab) };
}

export const closePageMenu = () => usePageUi.setState({ menuOpen: false, translationAsk: null });

export function pageMenuHidden(token: number | null = null) {
  const pending = afterMenu;
  if (!pending || pageUi().menuOpen || (token !== null && token !== pending.opening)) return;
  afterMenu = null;
  if (opening?.id !== pending.opening || !showsDocument(pending)) return;
  pending.run();
}

export const pageMenuHostGone = (token: number | null) => pageMenuHidden(token ?? opening?.id ?? null);

export function afterPageMenu(run: () => void) {
  if (afterMenu) return;
  const document = currentDocument();
  if (!pageUi().menuOpen || !document) {
    run();
    return;
  }
  afterMenu = { ...document, run };
  closePageMenu();
}

export type MenuPresentation = { phase: "appear" | "disappear" | "release" | "dismiss"; token: number };

export const isCurrentShowing = (token: number) => token > 0 && token === pageUi().menuOpening;

const isKnownShowing = (token: number) => Number.isInteger(token) && token > 0 && token <= openings;

export function pageMenuPresentation({ phase, token }: MenuPresentation) {
  if (!isKnownShowing(token)) return;
  if (phase === "appear") {
    if (isCurrentShowing(token)) markMenuPhase("appeared");
    return;
  }
  if (phase === "release") {
    if (isCurrentShowing(token) && opening?.id === token && pageUi().menuOpen) closePageMenu();
    return;
  }
  if (phase === "disappear") {
    if (isCurrentShowing(token)) markFindPhase("menuGone");
    pageMenuHidden(token);
    return;
  }
  pageMenuHidden(token);
  if (!isCurrentShowing(token) || pageUi().menuOpen) return;
  endMenuTiming();
  if (pageUi().menuPage !== "main") usePageUi.setState({ menuPage: "main" });
}

export function askTranslation() {
  const document = currentDocument();
  const tab = selectedTab();
  if (!document || !tab || !isSyncableUrl(document.url)) return;
  if (translationAsks(tab.isPrivate, pageUi().menuTranslation?.confirmed ?? false)) usePageUi.setState({ translationAsk: document });
  else translateDocument(tab, document.url);
}

export function confirmTranslation(asked: TranslationAsk | null = pageUi().translationAsk) {
  const live = pageUi().translationAsk;
  if (!asked || live !== asked) return;
  usePageUi.setState({ translationAsk: null });
  const tab = selectedTab();
  if (!tab || opening?.id !== asked.opening || !showsDocument(asked)) return;
  translateDocument(tab, asked.url);
}

export const cancelTranslationAsk = () => {
  if (pageUi().translationAsk) usePageUi.setState({ translationAsk: null });
};

export function releaseTranslationAsk(asked: TranslationAsk | null) {
  setTimeout(() => {
    if (asked && pageUi().translationAsk === asked) usePageUi.setState({ translationAsk: null });
  }, 0);
}

async function shareFrom(tab: BrowserTab) {
  const url = tabUrl(tab);
  if (!isSyncableUrl(url)) return;
  if (!shareOffersPrint()) {
    await shareLink(cleanUrl(url), cleanLinkTitle(tab.title, url));
    return;
  }
  const activity = await sharePageWithPrint(tab.id, cleanUrl(url), cleanLinkTitle(tab.title, url));
  if (activity === PRINT_ACTIVITY && !tab.isPrivate) countUsage("pages_printed");
  if (activity === HOME_SCREEN_ACTIVITY && !tab.isPrivate) countUsage("pages_added_to_home_screen");
}

export function canPrintPages(): boolean {
  try {
    return pages.canPrint();
  } catch {
    return false;
  }
}

export function printCurrentPage() {
  const tab = selectedTab();
  const url = tab ? tabUrl(tab) : null;
  if (!tab || !url || !isSyncableUrl(url)) return;
  afterPageMenu(() =>
    quietly(async () => {
      if ((await pages.print(tab.id)) && !tab.isPrivate) countUsage("pages_printed");
    }),
  );
}

export function canAddPagesToHomeScreen(): boolean {
  try {
    return pages.canAddToHomeScreen();
  } catch {
    return false;
  }
}

export function addCurrentToHomeScreen() {
  const tab = selectedTab();
  const url = tab ? tabUrl(tab) : null;
  if (!tab || tab.isPrivate || !url || !isSyncableUrl(url)) return;
  closePageMenu();
  quietly(async () => {
    const asked = await pages.addToHomeScreen(tab.id, cleanUrl(url)).catch(() => false);
    if (asked) countUsage("pages_added_to_home_screen");
    else showToast({ title: HOME_SCREEN_REFUSED, icon: "warning", outcome: "error" });
  });
}

export function canSummarizePages(): boolean {
  try {
    return pages.canSummarize();
  } catch {
    return false;
  }
}

export function summarizeCurrentPage() {
  const tab = selectedTab();
  if (!tab || !pageSummariesEnabled()) return;
  const navigation = usePages.getState().navigation[tab.id];
  const url = navigation?.url ?? tab.url;
  if (!isSyncableUrl(url) || navigation?.isLoading) return;
  const revision = pageSummariesRevision();

  afterPageMenu(() => {
    if (!pageSummariesEnabled() || pageSummariesRevision() !== revision) return;
    const current = selectedTab();
    const latest = usePages.getState().navigation[tab.id];
    if (current?.id !== tab.id || useBrowse.getState().surface !== "browsing" || latest?.isLoading || (latest?.url ?? current.url) !== url) return;
    quietly(() => pages.summarize(tab.id));
  });
}

export function openCurrentInApp() {
  const tab = selectedTab();
  closePageMenu();
  const url = tab ? (usePages.getState().navigation[tab.id]?.url ?? tab.url) : null;
  if (!url || !isSyncableUrl(url)) return;
  void settled(() => pages.openInApp(url), false).then((opened) => {
    if (!opened) showToast(NO_APP_FOR_LINK, "warning");
  });
}

export function openInDefaultBrowser() {
  const tab = selectedTab();
  closePageMenu();
  const url = tab ? (usePages.getState().navigation[tab.id]?.url ?? tab.url) : null;
  if (url && isSyncableUrl(url)) quietly(() => openExternal(url));
}

export function pinCurrentToMac() {
  if (!syncOffered()) return;
  const tab = selectedTab();
  if (!tab) return;
  const inTitle = copy().pinFeedbackInMenu && syncData().status.isEnabled;
  if (!inTitle) closePageMenu();
  void pinToMac(tab, () => openSettings({ page: "sync" }), inTitle ? showTitleFeedback : null);
}

export function sendCurrentTab(device: SyncedDevice) {
  const tab = selectedTab();
  closePageMenu();
  if (tab) void sendTab(tab, device);
}

function countSiteSettingsOpened() {
  markMenuPhase("siteSettingsOpened");
  if (!selectedTab()?.isPrivate) countUsage("page_menu_site_settings_opened");
}

export function openSiteSettings() {
  if (!pageUi().menuOpen) return;
  usePageUi.setState((ui) => ({ menuPage: "siteSettings", siteSettingsOpening: ui.siteSettingsOpening + 1 }));
  countSiteSettingsOpened();
  quietly(refreshSitePermissions);
  quietly(refreshSettings);
}

export const openDockedSiteSettings = () => showPageMenu(true);

export const closeMenuSubpage = () => usePageUi.setState({ menuPage: "main" });

export function chooseMenuAction(action: MenuActionId, run: () => void) {
  const remember = pageUi().menuOpen && selectedTab()?.isPrivate === false;
  run();
  if (remember) quietly(async () => setPreference("pageMenuActionUses", countMenuActionUse(currentPreferences().pageMenuActionUses, action)));
}

export function closeMenuSubpageFromNative(token: number) {
  if (isCurrentShowing(token) && siteSettingsInMenu()) closeMenuSubpage();
}

export const siteSettingsInMenu = (ui: { menuOpen: boolean; menuPage: string } = pageUi()) => ui.menuOpen && ui.menuPage === "siteSettings";

type SiteChange = "site_settings_zoom_changed" | "site_settings_night_shade_changed" | "site_settings_desktop_site_changed";

function siteChangeCounter(field: SiteChange): () => void {
  if (!siteSettingsInMenu() || selectedTab()?.isPrivate) return () => undefined;
  const count = usageCountingWindow();
  return () => count(field);
}

const withPage = (run: (id: string) => Promise<unknown>) => {
  const id = selectedId();
  if (id) quietly(() => run(id));
};

export const pageBack = () => {
  void pageHandle(selectedId())?.goBack();
};

export const pageForward = () => {
  void pageHandle(selectedId())?.goForward();
};

export const menuBack = () => {
  closePageMenu();
  pageBack();
};

export const menuForward = () => {
  closePageMenu();
  pageForward();
};

export const menuReload = () => {
  closePageMenu();
  void pageHandle(selectedId())?.reload();
};

export const retryPage = (tabId: string) => void pageHandle(tabId)?.reload();

export function retryPageByPerson(tabId: string) {
  if (findTab(currentTabs(), tabId)?.isPrivate === false) countUsage("pages_retried");
  retryPage(tabId);
}

export function visitDespiteCertificate(tabId: string, token: string) {
  if (!token) return;
  const isPrivate = findTab(currentTabs(), tabId)?.isPrivate ?? true;
  const count = isPrivate ? null : usageCountingWindow();
  quietly(async () => {
    if (await pages.visitDespiteCertificate(tabId, token)) count?.("certificate_warnings_bypassed");
  });
}

export function retryWhenOnline(tabId: string): () => void {
  const subscription = addOnlineAgainListener(() => {
    if (findTab(currentTabs(), tabId)?.isPrivate === false) countUsage("pages_reloaded_online");
    retryPage(tabId);
  });
  return () => subscription.remove();
}

export const menuStop = () => void pageHandle(selectedId())?.stopLoading();

export function editPageQuery() {
  beginPageSearch("rises");
}

function beginPageSearch(arrival: "rises" | "dockedMenu") {
  const tab = selectedTab();
  if (!tab) return;
  if (arrival === "rises") closePageMenu();
  presentSearch("page", searchQuery(tab.url) ?? tab.url, null, { currentUrl: tab.url, currentTabId: tab.id }, arrival);
  if (arrival === "dockedMenu") closePageMenu();
}

function afterDockedMenu(run: () => void) {
  afterPageMenu(() => {
    if (useBrowse.getState().surface === "browsing") run();
  });
}

export const editDockedPageQuery = () => {
  if (pageUi().menuOpen) beginPageSearch("dockedMenu");
};

export function copyCurrentLink() {
  const tab = selectedTab();
  if (!tab || !isSyncableUrl(tab.url)) return;
  const link = linkToCopy(tab.url);
  quietly(() => copyLink(link.text));
  haptic("success");
  showTitleFeedback(link.acknowledgement);
}

export function showTitleFeedback(text: string) {
  usePageUi.setState({ titleFeedback: text });
  setTimeout(() => {
    if (pageUi().titleFeedback === text) usePageUi.setState({ titleFeedback: null });
  }, TITLE_FEEDBACK_MS);
}

const PRINT_ACTIVITY = "com.apple.UIKit.activity.Print";
const HOME_SCREEN_ACTIVITY = "com.apple.UIKit.activity.AddToHomeScreen";

export function shareOffersPrint(): boolean {
  try {
    return Platform.OS === "ios" && pages.sharesWithPrint();
  } catch {
    return false;
  }
}

export function shareCurrentPage() {
  const tab = selectedTab();
  const url = tab ? tabUrl(tab) : null;
  if (!tab || !url || !isSyncableUrl(url)) return;
  afterPageMenu(() => quietly(() => shareFrom(tab)));
}

export function showReader() {
  const id = selectedId();
  if (!id) return;
  usePageUi.setState({ menuOpen: false, readerTabId: id });
}

export const closeReader = () => usePageUi.setState({ readerTabId: null });

export const readableContent = (id: string) => settled(() => pages.readableContent(id), null);

export const setReaderStep = (step: number) => setPreference("readerStep", step);
export const setReaderSerif = (serif: boolean) => setPreference("readerSerif", serif);
export const setReaderTheme = (theme: "light" | "sepia" | "dark") => setPreference("readerTheme", theme);

const usesSystemFind = () => {
  const value = launchValues().ArdiaAppFind;
  return value !== true && value !== "YES" && pages.hasSystemFind();
};

export function showFind() {
  const findIsPrivate = selectedTab()?.isPrivate ?? true;
  if (usesSystemFind()) {
    countUsage("find_opened_system");
    markFindPressed();
    const id = selectedId();
    closePageMenu();
    markFindPhase("menuClosing");
    if (!id) return;
    requestAnimationFrame(() => {
      if (selectedId() !== id) return;
      systemFindTab = id;
      quietly(async () => markFindPhase((await pages.presentSystemFind(id)) ? "navigatorVisible" : "navigatorPending"));
    });
    return;
  }
  countUsage("find_opened_bar");
  usePageUi.setState({ menuOpen: false, findOpen: true, findIsPrivate, findQuery: "" });
}

export function showDockedFind() {
  const tab = selectedTab();
  if (!tab) return;
  if (!tab.isPrivate) countUsage("find_opened_bar");
  afterDockedMenu(() => usePageUi.setState({ findOpen: true, findIsPrivate: tab.isPrivate, findQuery: "" }));
}

export function typeFind(query: string) {
  usePageUi.setState({ findQuery: query });
  withPage((id) => (query ? pages.find(id, query) : pages.endFind(id)));
}

export const findNext = () => withPage((id) => pages.findNext(id));
export const findPrevious = () => withPage((id) => pages.findPrevious(id));

export function closeFind() {
  const id = selectedId();
  if (pageUi().findOpen && !pageUi().findIsPrivate) countUsage("find_closed_bar");
  usePageUi.setState({ findOpen: false, findIsPrivate: true, findQuery: "" });
  if (id) {
    storeFind(id, null);
    quietly(() => pages.endFind(id));
  }
}

export function translatePage() {
  const tab = selectedTab();
  if (!tab || !isSyncableUrl(tabUrl(tab))) return;
  translateDocument(tab, tabUrl(tab));
}

function translateDocument(tab: BrowserTab, url: string) {
  closePageMenu();
  const { id, isPrivate } = tab;
  const translation = pageUi().menuTranslation;
  if (!isPrivate && translation && !translation.confirmed) usePageUi.setState({ menuTranslation: { ...translation, confirmed: true } });
  void (async () => {
    const remembered = await settled(() => pages.translationUrl(url), null);
    if (!isPrivate) {
      countUsage("pages_translated");
      await settled(() => pages.confirmTranslation(), undefined);
    }
    const now = findTab(currentTabs(), id);
    if (!now || tabUrl(now) !== url) return;
    await pageHandle(id)?.loadUrl(remembered ?? translationUrl(url, preferredLanguage()));
  })();
}

export function setNightShadeOn(on: boolean) {
  const target = menuSiteTarget();
  if (!target) return;
  const { tab, site, host, url } = target;
  const mode: NightShadeMode = on ? "always" : "disabled";
  const counted = siteChangeCounter("site_settings_night_shade_changed");
  const next = { ...site, nightShade: mode };
  const revision = writeSite(next);
  usePageUi.setState({ menuSite: next });
  void Promise.resolve()
    .then(() => pages.setNightShade(mode, host, tab.isPrivate))
    .then(counted, () => siteWriteFailed(next, revision, url));
}

let nightShadeDefaults = 0;

export function nightShadeDefaultChanged() {
  nightShadeDefaults++;
  knownSites.clear();
  preparedSite = null;
  const now = opening;
  const tab = selectedTab();
  if (!pageUi().menuOpen || !now || !tab || tab.id !== now.tabId) return;
  const url = tabUrl(tab);
  const host = hostOf(url);
  if (!host || host !== now.host) return;
  if (pageUi().menuSite) usePageUi.setState({ menuSite: null });
  void readMenuSite(url, host, tab.isPrivate).then(publishSite, () => undefined);
}

const zoomQueues = new Map<string, { url: string; generation: number; result: Promise<number | null> }>();
const zoomsReadBack = new WeakMap<object, number>();

function zoomed(levelFor: (zoom: number) => number | undefined) {
  const id = selectedId();
  if (!id) return;
  const navigation = usePages.getState().navigation[id];
  const url = navigation?.url;
  if (!url || !isSyncableUrl(url)) return;
  const generation = navigation.navigationGeneration;
  if (generation === undefined) return;
  const counted = siteChangeCounter("site_settings_zoom_changed");
  const queued = zoomQueues.get(id);
  const step = (queued?.result ?? Promise.resolve(null)).then(async (previous) => {
    const state = usePages.getState().navigation[id];
    if (selectedId() !== id || state?.url !== url || state.navigationGeneration !== generation) return null;
    const queuedZoom = queued?.url === url && queued.generation === generation ? previous : null;
    const before = queuedZoom ?? zoomsReadBack.get(state) ?? state.pageZoom;
    const level = levelFor(before);
    if (level === undefined) return before;
    const after = await pages.setPageZoom(id, level, url, generation);
    if (after === null) return null;
    if (usePages.getState().navigation[id] === state) zoomsReadBack.set(state, after);
    if (Math.abs(after - before) > 0.001) counted();
    return after;
  });
  const pending = { url, generation, result: step.catch(() => null) };
  zoomQueues.set(id, pending);
  void pending.result.then(() => {
    if (zoomQueues.get(id) === pending) zoomQueues.delete(id);
  });
}

export function siteSettingsZoomContext(tabId: string, siteOpening: number, navigation: { url: string | null; navigationGeneration?: number } | undefined): string | null {
  return navigation?.url && navigation.navigationGeneration !== undefined ? `${tabId}:${siteOpening}:${navigation.navigationGeneration}:${navigation.url}` : null;
}

function zoomSiteSettings(context: string | null, levelFor: (zoom: number) => number | undefined) {
  const id = selectedId();
  const ui = pageUi();
  if (!id || opening?.tabId !== id || !siteSettingsInMenu(ui) || !context) return;
  if (context !== siteSettingsZoomContext(id, ui.siteSettingsOpening, usePages.getState().navigation[id])) return;
  zoomed(levelFor);
}

export function stepSiteZoom(direction: -1 | 1, context: string) {
  const levels = pageUi().zoomLevels;
  zoomSiteSettings(context, (zoom) => nextZoomLevel(zoom, levels, direction));
}

export const resetSiteZoom = (context: string | null) => zoomSiteSettings(context, () => 1);
export const zoomOut = () => zoomed((zoom) => nextZoomLevel(zoom, pageUi().zoomLevels, -1));
export const zoomIn = () => zoomed((zoom) => nextZoomLevel(zoom, pageUi().zoomLevels, 1));

let pickerClosingTabId: string | null = null;
let myFiltersQueue: Promise<unknown> = Promise.resolve();

function serializeMyFilters<T>(run: () => Promise<T>): Promise<T> {
  const next = myFiltersQueue.then(run, run);
  myFiltersQueue = next.catch(() => undefined);
  return next;
}

function isCurrentDocument(tabId: string, baseUrl: string): boolean {
  const live = findTab(currentTabs(), tabId);
  return Boolean(live && stripFragment(tabUrl(live)) === baseUrl);
}

function recordSessionHidden(tabId: string, url: string, selectors: readonly string[]) {
  if (!selectors.length) return;
  const baseUrl = stripFragment(url);
  if (!baseUrl || !isCurrentDocument(tabId, baseUrl)) return;
  const current = pageUi().sessionHidden ?? {};
  const existing = current[tabId];
  const base = existing && existing.url === baseUrl ? existing.selectors : [];
  const merged = [...new Set([...base, ...selectors])];
  usePageUi.setState({ sessionHidden: { ...current, [tabId]: { url: baseUrl, selectors: merged } } });
}

function clearSessionHidden(tabId: string, expectedUrl?: string) {
  const current = pageUi().sessionHidden;
  if (!current || !(tabId in current)) return;
  if (expectedUrl !== undefined && current[tabId]?.url !== expectedUrl) return;
  const next = { ...current };
  delete next[tabId];
  usePageUi.setState({ sessionHidden: next });
}

function pruneSessionHidden(tabs: ReturnType<typeof currentTabs>) {
  const current = pageUi().sessionHidden;
  if (!current) return;
  let changed = false;
  const next: Record<string, { url: string; selectors: string[] }> = {};
  for (const [id, entry] of Object.entries(current)) {
    if (findTab(tabs, id)) next[id] = entry;
    else changed = true;
  }
  if (changed) usePageUi.setState({ sessionHidden: next });
}

function samePickerDocument(tabId: string, url: string | null): boolean {
  const live = findTab(currentTabs(), tabId);
  if (!live || tabUrl(live) !== url) return false;
  return !usePages.getState().navigation[tabId]?.isLoading;
}

async function evaluatePicker<T>(tabId: string, script: string): Promise<T | null> {
  const raw = await settled(() => pages.evaluate(tabId, script), null);
  if (raw === null) return null;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
}

export function startHidingItems() {
  const tab = selectedTab();
  if (!tab) return;
  const navigation = usePages.getState().navigation[tab.id];
  const url = navigation?.url ?? tab.url;
  if (!isSyncableUrl(url) || navigation?.isLoading) return;
  const maxSelectorLength = maxSelectorLengthForHost(urlHostname(url));
  afterPageMenu(() => {
    const current = selectedTab();
    if (!current || current.id !== tab.id || useBrowse.getState().surface !== "browsing") return;
    usePageUi.setState({ hidingTabId: tab.id });
    quietly(async () => {
      const started = await evaluatePicker<boolean>(tab.id, pickerStartScript(112, maxSelectorLength));
      if (started === true) {
        if (!tab.isPrivate) countUsage("hide_items_opened");
        return;
      }
      if (pageUi().hidingTabId === tab.id) {
        usePageUi.setState({ hidingTabId: null });
        if (!tab.isPrivate) countUsage("hide_items_failed");
        showToast({ title: "Couldn’t Hide Items on This Page", icon: "warning", outcome: "error" });
      }
    });
  });
}

export function hideSelectedItem() {
  const id = pageUi().hidingTabId;
  if (!id) return;
  const tab = findTab(currentTabs(), id);
  quietly(async () => {
    const result = await evaluatePicker<PickerHideResult>(id, pickerHideSelectedScript());
    if (result?.selector) haptic("success");
    else if (result?.failed) {
      if (tab && !tab.isPrivate) countUsage("hide_items_rejected");
      showToast({ title: "Couldn’t Hide That Item", icon: "warning", outcome: "error" });
    }
  });
}

export function widenHiddenSelection() {
  const id = pageUi().hidingTabId;
  if (!id) return;
  quietly(async () => {
    const result = await evaluatePicker<PickerSelectionResult>(id, pickerWiderScript());
    if (result?.selected) haptic("detent");
  });
}

export function narrowHiddenSelection() {
  const id = pageUi().hidingTabId;
  if (!id) return;
  quietly(async () => {
    const result = await evaluatePicker<PickerSelectionResult>(id, pickerNarrowerScript());
    if (result?.selected) haptic("detent");
  });
}

export function undoHiddenItem() {
  const id = pageUi().hidingTabId;
  if (!id) return;
  quietly(async () => {
    const result = await evaluatePicker<PickerHideResult>(id, pickerUndoScript());
    if (result?.selector) haptic("detent");
  });
}

export function finishHidingItems() {
  const id = pageUi().hidingTabId;
  if (!id || pickerClosingTabId === id) return;
  const tab = findTab(currentTabs(), id);
  const url = tab ? tabUrl(tab) : null;
  const host = urlHostname(url);
  pickerClosingTabId = id;
  quietly(async () => {
    let result: PickerDoneResult | null;
    try {
      result = await evaluatePicker<PickerDoneResult>(id, pickerDoneScript());
      if (result === null) {
        if (!samePickerDocument(id, url) && pageUi().hidingTabId === id) usePageUi.setState({ hidingTabId: null });
        if (tab && !tab.isPrivate) countUsage("hide_items_failed");
        showToast({ title: "Couldn’t Save Hidden Items", icon: "warning", outcome: "error" });
        return;
      }
      if (pageUi().hidingTabId === id) usePageUi.setState({ hidingTabId: null });
    } finally {
      if (pickerClosingTabId === id) pickerClosingTabId = null;
    }
    const hidden = Array.isArray(result.hidden) ? result.hidden.filter((item): item is string => typeof item === "string") : [];
    if (!hidden.length) return;
    if (tab && !tab.isPrivate && host) {
      await serializeMyFilters(async () => {
        const state = await settled(() => blocking.state(), null);
        const currentFilters = state?.myFilters;
        if (currentFilters === undefined) {
          if (url) recordSessionHidden(id, url, hidden);
          countUsage("hide_items_failed");
          showToast({ title: "Couldn’t Save Hidden Items", icon: "warning", outcome: "error" });
          return;
        }
        const { text, added, existing, rejected } = addHiddenFilters(currentFilters, host, hidden);
        if (rejected.length > 0) countUsage("hide_items_rejected");
        if (added === 0 && existing === 0 && rejected.length > 0) {
          if (url) recordSessionHidden(id, url, hidden);
          showToast({ title: "Couldn’t Save Hidden Items", icon: "warning", outcome: "error" });
          return;
        }
        if (added > 0) {
          const saved = await applyMyFilters(text, { silent: true });
          if (!saved || saved.isTooLarge) {
            if (url) recordSessionHidden(id, url, hidden);
            countUsage(saved?.isTooLarge ? "hide_items_rejected" : "hide_items_failed");
            showToast({
              title: saved?.isTooLarge ? "Custom Filter List Is Full" : "Couldn’t Save Hidden Items",
              icon: "warning",
              outcome: "error",
            });
            return;
          }
          countUsage("hide_items_saved");
        }
        const owned = new Set(hiddenSelectorsForHost(text, host));
        const unowned = hidden.filter((selector) => !owned.has(selector));
        if (unowned.length > 0 && url) recordSessionHidden(id, url, unowned);
        const count = added + existing;
        const blockersEnabled = url ? await settled(() => blocking.isEnabledForSite(url, false), true) : true;
        haptic("success");
        showToast({
          title: count === 1 ? "Hid 1 Item" : `Hid ${count} Items`,
          detail: blockersEnabled ? null : "Turn on Content Blockers to keep hidden after reload",
          icon: "checkmark",
        });
      });
      return;
    }
    if (tab && url) recordSessionHidden(id, url, hidden);
    haptic("success");
    showToast({
      title: hidden.length === 1 ? "Hid 1 Item" : `Hid ${hidden.length} Items`,
      detail: tab && !tab.isPrivate ? "Won’t stay hidden after reload" : null,
      icon: "checkmark",
    });
  });
}

function cancelHiding(force: boolean) {
  const id = pageUi().hidingTabId;
  if (!id) return;
  if (force) {
    usePageUi.setState({ hidingTabId: null });
    quietly(() => evaluatePicker(id, pickerCancelScript()));
    return;
  }
  if (pickerClosingTabId === id) return;
  const tab = findTab(currentTabs(), id);
  const url = tab ? tabUrl(tab) : null;
  pickerClosingTabId = id;
  quietly(async () => {
    try {
      const result = await evaluatePicker<PickerCancelResult>(id, pickerCancelScript());
      if (result?.cancelled === true) {
        if (pageUi().hidingTabId === id) usePageUi.setState({ hidingTabId: null });
        return;
      }
      if (!samePickerDocument(id, url) && pageUi().hidingTabId === id) usePageUi.setState({ hidingTabId: null });
      if (tab && !tab.isPrivate) countUsage("hide_items_failed");
      showToast({ title: "Couldn’t Cancel Hiding Items", icon: "warning", outcome: "error" });
    } finally {
      if (pickerClosingTabId === id) pickerClosingTabId = null;
    }
  });
}

export function cancelHidingItems() {
  cancelHiding(false);
}

export function showHiddenItems() {
  const tab = selectedTab();
  if (!tab) return;
  const url = tabUrl(tab);
  const baseUrl = stripFragment(url);
  const sessionEntry = pageUi().sessionHidden?.[tab.id];
  const sessionSelectors = sessionEntry && sessionEntry.url === baseUrl ? sessionEntry.selectors : [];
  const host = tab.isPrivate ? null : urlHostname(url);
  if (!host && !sessionSelectors.length) return;
  closePageMenu();
  quietly(async () => {
    if (!host) {
      const unhid = await evaluatePicker<boolean>(tab.id, pickerUnhideScript(sessionSelectors));
      if (unhid !== true) {
        if (!tab.isPrivate) countUsage("hide_items_failed");
        showToast({ title: "Couldn’t Show Hidden Items", icon: "warning", outcome: "error" });
        return;
      }
      clearSessionHidden(tab.id, baseUrl);
      if (!tab.isPrivate) countUsage("hide_items_restored");
      haptic("success");
      showToast({ title: sessionSelectors.length === 1 ? "Showed 1 Hidden Item" : `Showed ${sessionSelectors.length} Hidden Items`, icon: "checkmark" });
      return;
    }
    await serializeMyFilters(async () => {
      const latestEntry = pageUi().sessionHidden?.[tab.id];
      const latestSession = latestEntry && latestEntry.url === baseUrl ? latestEntry.selectors : [];
      const state = await settled(() => blocking.state(), null);
      const currentFilters = state?.myFilters;
      if (currentFilters === undefined) {
        if (latestSession.length > 0) {
          const unhid = await evaluatePicker<boolean>(tab.id, pickerUnhideScript(latestSession));
          if (unhid === true) {
            clearSessionHidden(tab.id, baseUrl);
            countUsage("hide_items_restored");
            haptic("success");
            showToast({ title: latestSession.length === 1 ? "Showed 1 Hidden Item" : `Showed ${latestSession.length} Hidden Items`, icon: "checkmark" });
            return;
          }
        }
        countUsage("hide_items_failed");
        showToast({ title: "Couldn’t Show Hidden Items", icon: "warning", outcome: "error" });
        return;
      }
      const { text, removedSelectors } = removeHiddenFiltersForHost(currentFilters, host);
      if (!removedSelectors.length && !latestSession.length) return;
      if (removedSelectors.length > 0) {
        const saved = await applyMyFilters(text, { silent: true });
        if (!saved || saved.isTooLarge) {
          countUsage("hide_items_failed");
          showToast({ title: "Couldn’t Show Hidden Items", icon: "warning", outcome: "error" });
          return;
        }
      }
      const restored = [...new Set([...removedSelectors, ...latestSession])];
      const now = findTab(currentTabs(), tab.id);
      if (removedSelectors.length === 0) {
        if (!now || stripFragment(tabUrl(now)) !== baseUrl) {
          clearSessionHidden(tab.id, baseUrl);
          return;
        }
        const unhid = await evaluatePicker<boolean>(tab.id, pickerUnhideScript(restored));
        if (unhid !== true) {
          countUsage("hide_items_failed");
          showToast({ title: "Couldn’t Show Hidden Items", icon: "warning", outcome: "error" });
          return;
        }
        clearSessionHidden(tab.id, baseUrl);
      } else {
        clearSessionHidden(tab.id, baseUrl);
        if (now && stripFragment(tabUrl(now)) === baseUrl) {
          await evaluatePicker(tab.id, pickerUnhideScript(restored));
          const after = findTab(currentTabs(), tab.id);
          if (after && stripFragment(tabUrl(after)) === baseUrl) await pageHandle(tab.id)?.reload();
        }
      }
      countUsage("hide_items_restored");
      haptic("success");
      showToast({ title: restored.length === 1 ? "Showed 1 Hidden Item" : `Showed ${restored.length} Hidden Items`, icon: "checkmark" });
    });
  });
}

export function setDesktopSite(on: boolean) {
  const counted = siteChangeCounter("site_settings_desktop_site_changed");
  closePageMenu();
  const id = selectedId();
  if (!id) return;
  quietly(async () => {
    await pages.setDesktopSite(id, on);
    counted();
  });
}

export function setBlockersOn(on: boolean) {
  const target = menuSiteTarget();
  if (!target) return;
  const { tab, site, host, url } = target;
  closePageMenu();
  const next = { ...site, blockersEnabled: on };
  const revision = writeSite(next);
  quietly(async () => {
    const written = await settled(async () => {
      await blocking.setEnabledForSite(url, on, tab.isPrivate);
      return true;
    }, false);
    if (!written) {
      siteWriteFailed(next, revision, url);
      return;
    }
    showToast(blockersToast(on, host), on ? "blocking" : "warning");
    const now = findTab(currentTabs(), tab.id);
    if (now && tabUrl(now) === url) await pageHandle(tab.id)?.reload();
  });
}

export function answerRequest(pageId: string, request: Request, answer: PageRequestAnswer) {
  if (pageRequest(pageId)?.id === request.id) storeRequest(pageId, null);
  const isPrivate = findTab(currentTabs(), pageId)?.isPrivate ?? true;
  const downloadField = request.kind === "download" && !isPrivate ? (answer.type === "accept" ? "download_prompts_accepted" : "download_prompts_dismissed") : null;
  const count = downloadField ? usageCountingWindow() : null;
  quietly(async () => {
    const answered = await whileAwayForPage(request, answer, () => pages.answerRequest(pageId, request.id, answer));
    if (answered && downloadField) count?.(downloadField);
  });
}

export const dismissPress = () => usePageUi.setState({ press: null });

export function pressAction(press: Press, action: PressAction) {
  dismissPress();
  const opener = findTab(currentTabs(), press.tabId);
  const plan = pressPlan(press, action, opener?.isPrivate ?? false, isSyncableUrl);
  switch (plan.kind) {
    case "open": {
      const tab = openNewTab({ url: plan.url, origin: "link", after: plan.after, selecting: false, isPrivate: plan.isPrivate });
      if (plan.background) void openPageInBackground(tab.id, plan.url, plan.isPrivate);
      else openTab(tab.id);
      return;
    }
    case "copy": {
      const link = linkToCopy(plan.url);
      quietly(() => copyLink(link.text));
      haptic("success");
      showToast(link.acknowledgement, "link");
      return;
    }
    case "share":
      quietly(() => shareLink(cleanUrl(plan.url), cleanLinkTitle("", plan.url)));
      return;
    case "download":
      quietly(() => pages.download(plan.pageId, plan.url));
      return;
    case "none":
      return;
  }
}

async function openPopup(openerId: string, popupId: string, url: string | null, isPrivate: boolean, inBackground: boolean) {
  const tab = openNewTab({ url: url ?? "about:blank", origin: "link", after: openerId, selecting: false, isPrivate });
  const opened = await settled(() => pages.openPopup(tab.id, popupId), false);
  if (!opened) closeTabById(tab.id);
  else if (!inBackground) openTab(tab.id);
}

function downloadEvent(event: DownloadEvent) {
  if (event.name === "downloads.progress") {
    downloadsProgressed(event.downloads);
    return;
  }
  if (event.name === "downloads.cancelled") {
    downloadCancelledElsewhere(event.id);
    return;
  }
  if (event.name === "downloads.retryRequested") {
    void downloadRetryRequested(event.id);
    return;
  }
  if (event.failure === "privateSessionEnded") {
    downloadDropped(event);
    return;
  }
  downloadFinished(event);
}

function pageEvent(event: PageEngineEvent) {
  switch (event.name) {
    case "page.find":
      storeFind(event.pageId, event.result);
      return;
    case "page.request":
      storeRequest(event.pageId, event.request);
      return;
    case "page.fullscreen":
      storeFullscreen(event.pageId, event.isFullscreen);
      return;
    case "page.popup":
      void openPopup(event.pageId, event.popupId, event.url, event.isPrivate, event.inBackground === true);
      return;
    case "page.download":
      downloadStarted(event);
      return;
    case "page.longPress":
      if (event.pageId !== selectedId()) return;
      haptic("lift");
      usePageUi.setState({ press: { tabId: event.pageId, target: event.target, x: event.x, y: event.y } });
      return;
    case "page.externalAppMissing":
      showToast({ title: NO_APP_FOR_LINK, icon: "warning", outcome: "error" });
      return;
    case "page.summaryOpened": {
      const field = event.isPrivate ? null : pageSummaryOpenedCount(event.trigger);
      if (field) countUsage(field);
      return;
    }
    case "page.summaryShared":
      if (!event.isPrivate) countUsage("page_summaries_shared");
      return;
    case "page.summarySettled":
      if (!event.isPrivate) for (const field of [...pageSummarySettledCounts(event.outcome, event.chatGPTFellBack), ...geminiNanoMissingCount(event.geminiNanoMissing)]) countUsage(field);
      return;
    case "pages.dark":
      notePageDark(event.dark);
      return;
    case "pages.videoAssistant":
      countVideoAssistant(event, countUsage);
      return;
    case "pages.webVideo": {
      const field = webVideoCount(event.outcome);
      if (field && !event.isPrivate) countUsage(field);
      return;
    }
    case "pages.media":
      takeMediaEvent(event);
      return;
    case "pages.mediaReturn":
      returnToMediaTab(event.pageId);
      return;
    case "pages.scriptlets":
      if (!event.isPrivate) countUsage("scriptlet_pages");
      return;
    case "pages.tabWritesFailed":
      countUsage("tab_writes_stalled");
      return;
    default:
      return;
  }
}

let started = false;

export function startPageUi() {
  if (started) return;
  started = true;
  listenToPages(pageEvent);
  startMediaSettings();
  watchDownloadSlot();
  void refreshPageSummariesEnabled();
  try {
    downloads.addListener(downloadEvent);
  } catch {
    return;
  }
}

export const openInOtherApp = (url: string) => quietly(() => openExternal(url));

export function handleSystemBack(): boolean {
  if (onboardingBack()) return true;
  if (useVoice.getState().presented) {
    closeVoiceSearch();
    return true;
  }
  if (popSettings()) return true;
  if (libraryBack()) return true;
  const { surface, sheet } = useBrowse.getState();
  const id = selectedId();
  const ui = pageUi();
  if (searchState().open && surface !== "browsing") {
    cancelSearch();
    return true;
  }
  if (sheet) {
    const backToSettings = takeSheetFromSettings();
    closeArchive();
    if (backToSettings) openSettings();
    return true;
  }
  if (surface === "deck") return dismissArchiveCard();
  if (surface === "browsing" && deckPullCommitted()) return true;
  const layer = backLayer({
    isFullscreen: surface === "browsing" && pageIsFullscreen(id),
    hasRequest: surface === "browsing" && pageRequest(id) !== null,
    isSearching: searchState().open,
    hasPressMenu: ui.press !== null,
    isReading: ui.readerTabId !== null,
    isMenuOpen: ui.menuOpen,
    isOnMenuSubpage: ui.menuPage !== "main",
    isHidingItems: ui.hidingTabId !== null,
    isFinding: ui.findOpen,
    canGoBack: surface === "browsing" && Boolean(id && usePages.getState().navigation[id]?.canGoBack),
    hasTab: surface === "browsing" && id !== null,
  });
  switch (layer) {
    case "fullscreen":
      if (id) quietly(() => pages.exitFullscreen(id));
      return true;
    case "request": {
      const request = pageRequest(id);
      if (id && request) answerRequest(id, request as Request, { type: "dismiss" });
      return true;
    }
    case "tray":
      cancelSearch();
      return true;
    case "pressMenu":
      dismissPress();
      return true;
    case "reader":
      closeReader();
      return true;
    case "menuSubpage":
      closeMenuSubpage();
      return true;
    case "menu":
      closePageMenu();
      return true;
    case "hideItems":
      cancelHidingItems();
      return true;
    case "find":
      closeFind();
      return true;
    case "pageHistory":
      void pageHandle(id)?.goBack();
      return true;
    case "deck":
      if (id && closeTabBackToOpeningApp(id)) return false;
      void showDeck();
      return true;
    default:
      return false;
  }
}

function closePageLayers() {
  afterMenu = null;
  opening = null;
  cancelTranslationAsk();
  const ui = pageUi();
  if (ui.hidingTabId) cancelHiding(true);
  if (ui.menuOpen || ui.findOpen || ui.readerTabId || ui.press) {
    if (ui.findOpen) closeFind();
    usePageUi.setState({ menuOpen: false, readerTabId: null, press: null });
  }
  if (canSummarizePages()) quietly(() => pages.dismissSummaries());
}

useBrowse.subscribe((browse, previous) => {
  if (browse.surface !== previous.surface) closePageLayers();
});

let systemFindTab: string | null = null;

function leaveSystemFind() {
  const id = systemFindTab;
  systemFindTab = null;
  if (id) quietly(() => pages.endFind(id));
}

useTabs.subscribe((tabs, previous) => {
  pruneSessionHidden(tabs);
  if (tabs.selectedId === previous.selectedId) return;
  if (systemFindTab !== null && systemFindTab !== tabs.selectedId) leaveSystemFind();
  closePageLayers();
});

usePages.subscribe((pagesNow, pagesBefore) => {
  const id = selectedId();
  if (!id) return;
  const navigation = pagesNow.navigation[id];
  const before = pagesBefore.navigation[id];
  if (!navigation || navigation === before) return;
  if (siteSettingsInMenu() && navigation.url !== before?.url) closeMenuSubpage();
  if (before && (stripFragment(before.url) !== stripFragment(navigation.url) || (navigation.isLoading && !before.isLoading))) {
    if (pageUi().hidingTabId === id) cancelHiding(true);
    clearSessionHidden(id);
  }
  if (navigation.isLoading) return;
  followOpenMenuHost();
  preparePageMenu();
  if (!before || before.isLoading || before.url !== navigation.url) prepareSearch();
});

