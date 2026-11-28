import { create } from "zustand";
import { pagePanelOf, type PanelSpec, type PageSide, type PluginManifest } from "../../lib/pluginManifest";
import { minimizedUrl } from "../../lib/urlParts";
import { useBrowser } from "../browser/store";
import { activeTabId, viewTabIds } from "../browser/model";
import { openSplitPane } from "../splits/actions";
import { notePlugin } from "../telemetry/pluginCounts";
import type { ConsentToken } from "../telemetry/choice";
import { isPagePath, pluginPageOf, pluginPagePath, pluginPageUrl, showsPluginPage } from "./pageNames";
import { tabDestination } from "../pages/urls";
import { activeManifest, currentPlugins, usePlugins, type PluginsStore } from "./store";
import { eligibleKind, isEligibleTab } from "../automation/automationWindows";
import { ensurePluginActivated, pluginReadyRun } from "./activation";
import { routeAppPage } from "../tabs/appPageHistory";
import { replacePluginPageVisit } from "./pageVisits";
import { isFields, ownValue } from "../../lib/decode";
import { pluginPlatformPreview } from "./preview";

export { isPagePath, pluginPageOf, pluginPagePath, pluginPageUrl };

type PageContext = { tabId: string; url: string; title: string };
type HandedContext = { plugin: string; approved: string; pageUrl: string; context: PageContext };

export const usePluginPages = create<{ contexts: Record<string, HandedContext> }>()(() => ({ contexts: {} }));

function isLive(handed: HandedContext, tabId: string): boolean {
  const plugins = currentPlugins();
  const tab = useBrowser.getState().tabs[tabId];
  return (
    !!tab &&
    tab.url === handed.pageUrl &&
    (!pluginPlatformPreview() || tabDestination(tab) === handed.pageUrl) &&
    !!activeManifest(plugins, handed.plugin)?.permissions.tabs &&
    plugins.records[handed.plugin]?.approved === handed.approved
  );
}

export function pageContextOf(tabId: string): PageContext | null {
  const handed = usePluginPages.getState().contexts[tabId];
  return handed && isLive(handed, tabId) ? handed.context : null;
}

function dropStalePageContexts() {
  const { contexts } = usePluginPages.getState();
  const stale = Object.keys(contexts).filter((tabId) => !isLive(contexts[tabId]!, tabId));
  if (!stale.length) return;
  usePluginPages.setState((p) => {
    const kept = { ...p.contexts };
    for (const tabId of stale) delete kept[tabId];
    return { contexts: kept };
  });
}

let watchingContexts = false;

export function watchPageContexts() {
  if (watchingContexts) return;
  watchingContexts = true;
  useBrowser.subscribeTo(["tabs"], (s, prev) => {
    if (s.tabs !== prev.tabs) dropStalePageContexts();
  });
  usePlugins.subscribe((s, prev) => {
    if (s.records !== prev.records || s.listings !== prev.listings) dropStalePageContexts();
  });
}

function withParam(url: string, key: string, value: string): string {
  const cut = url.indexOf("#");
  const [head, fragment] = cut < 0 ? [url, ""] : [url.slice(0, cut), url.slice(cut)];
  return `${head}${head.includes("?") ? "&" : "?"}${key}=${encodeURIComponent(value)}${fragment}`;
}

const PANEL_PARAM = "ardiaPanel";
const PANEL_IN_PATH = new RegExp(`[?&]${PANEL_PARAM}=([A-Za-z0-9_-]{1,40})(?:&|$)`);

export const panelOfPath = (path: string): string | null => PANEL_IN_PATH.exec(path)?.[1] ?? null;
export const panelPath = (panelId: string) => `?${PANEL_PARAM}=${panelId}`;
const hasPagePanels = (m: PluginManifest | null | undefined) => !!m?.contributes.panels.some((p) => p.mode === "tab" || p.mode === "split");

function pagePanelAt(m: PluginManifest, path: string): PanelSpec | null {
  const panelId = panelOfPath(path);
  return (panelId ? m.contributes.panels.find((p) => p.id === panelId && (p.mode === "tab" || p.mode === "split")) : pagePanelOf(m.contributes.panels)) ?? null;
}

function pageFileOf(m: PluginManifest, path: string): string | null {
  return pagePanelAt(m, path)?.file ?? null;
}

export const PLUGIN_PAGE_SYMBOL = "puzzlepiece.extension";

export function pluginPageSymbol(s: Pick<PluginsStore, "listings">, url: string | null | undefined): string | null {
  if (!pluginPlatformPreview()) return null;
  const name = pluginPageOf(url);
  if (!name) return null;
  const m = ownValue(s.listings, name)?.manifest;
  if (!m) return PLUGIN_PAGE_SYMBOL;
  const path = pluginPagePath(url ?? "");
  return pagePanelAt(m, path)?.icon || m.icon || PLUGIN_PAGE_SYMBOL;
}

export function pluginPageSurface(s: Pick<PluginsStore, "listings">, url: string | null | undefined): "card" | "glass" {
  if (!pluginPlatformPreview()) return "card";
  const name = pluginPageOf(url);
  const m = name ? ownValue(s.listings, name)?.manifest : null;
  return m && pagePanelAt(m, pluginPagePath(url ?? ""))?.surface === "glass" ? "glass" : "card";
}

export function pageRoutes(s: Pick<PluginsStore, "listings" | "records">, name: string, path = ""): boolean {
  const m = activeManifest(s, name);
  return !!m && isPagePath(path) && !!pagePanelAt(m, path)?.routes;
}

function routeRequest(body: string): { path: string; replace: boolean } | null {
  let request: unknown = null;
  try {
    request = JSON.parse(body);
  } catch {}
  return isFields(request) && typeof request.path === "string" ? { path: request.path, replace: request.replace === true } : null;
}

export function routePluginPage(tabId: string, name: string, body: string): boolean {
  if (!pluginPlatformPreview()) return false;
  const s = useBrowser.getState();
  const tab = s.tabs[tabId];
  const request = routeRequest(body);
  const shown = tab ? (tab.page.kind === "loaded" || tab.page.kind === "adopted" ? (tab.page.nav?.url ?? tab.url) : tab.url) : "";
  const shownPath = pluginPagePath(shown);
  const allowed =
    !!tab && !!request && pluginPageOf(shown) === name && eligibleKind(s, tab.windowId) !== null && isPagePath(request.path) &&
    pageRoutes(currentPlugins(), name, shownPath) && panelOfPath(request.path) === panelOfPath(shownPath);
  if (!allowed) {
    notePlugin("plugin_page_navigation_refusals");
    return false;
  }
  const target = pluginPageUrl(name, request.path);
  if (routeAppPage(tabId, target, request.replace)) {
    notePlugin("plugin_page_navigations");
    if (request.replace) replacePluginPageVisit(tabId, pluginPageUrl(name, shownPath), target);
  }
  return true;
}

export function wakeForFilePage(name: string, path = "") {
  const m = activeManifest(currentPlugins(), name);
  const panel = m && isPagePath(path) ? pagePanelAt(m, path) : null;
  if (!m || m.main === null || !panel?.file || pluginReadyRun(name) !== null) return;
  void ensurePluginActivated(name, `onPanel:${panel.id}`).catch(() => {});
}

export function pageViewUrl(s: Pick<PluginsStore, "listings" | "records">, name: string, path = ""): string | null {
  const m = activeManifest(s, name);
  const source = m && isPagePath(path) ? pageFileOf(m, path) : null;
  if (!source) return null;
  const file = `ardia-plugin://${name}/${source.split("/").map(encodeURIComponent).join("/")}`;
  return path ? withParam(file, "ardiaPath", path) : file;
}

export function shownContext(s: Pick<PluginsStore, "listings" | "records">, name: string, context: PageContext | null): PageContext | null {
  const permissions = activeManifest(s, name)?.permissions;
  if (!context || !permissions?.tabs) return null;
  return permissions.fullUrls ? context : { ...context, url: minimizedUrl(context.url) };
}

function contextOf(name: string, tabId: string | null): PageContext | null {
  const m = activeManifest(currentPlugins(), name);
  const s = useBrowser.getState();
  const tab = tabId ? s.tabs[tabId] : undefined;
  if (!m || !tab || !m.permissions.tabs || !isEligibleTab(s, tab.id) || pluginPageOf(tab.url)) return null;
  return { tabId: tab.id, url: tab.url, title: tab.customTitle || tab.title };
}

export function openPluginPage(windowId: string, name: string, how: { split?: boolean; side?: PageSide; context?: boolean; path?: string; consent?: ConsentToken | null } = {}): string | null {
  if (!hasPagePanels(activeManifest(currentPlugins(), name))) return null;
  const path = how.path ?? "";
  if (!isPagePath(path)) return null;
  const s = useBrowser.getState();
  if (!eligibleKind(s, windowId)) return null;
  const url = pluginPageUrl(name, path);
  const anchor = activeTabId(s, windowId);
  const preview = pluginPlatformPreview();
  const existing =
    viewTabIds(s, windowId).find((id) => {
      const t = s.tabs[id];
      if (!preview) return pluginPageOf(t?.url ?? "") === name && pluginPagePath(t?.url ?? "") === path;
      return !!t && showsPluginPage(tabDestination(t), name, path);
    }) ?? null;
  const context = how.context ? contextOf(name, anchor ?? null) : null;
  let tabId: string | null;
  if (how.split && anchor && anchor !== existing) {
    tabId = openSplitPane(windowId, existing ? { tabId: existing, anchorTabId: anchor, side: how.side ?? "right" } : { url, anchorTabId: anchor, side: how.side ?? "right" });
    if (tabId) notePlugin("plugin_split_opens", how.consent);
  } else if (existing) {
    s.activate(existing);
    tabId = existing;
  } else {
    tabId = s.newTab(windowId, { url });
  }
  if (!tabId) return null;
  wakeForFilePage(name, path);
  notePlugin("plugin_page_opens", how.consent);
  const approved = currentPlugins().records[name]?.approved ?? "";
  const opened = useBrowser.getState().tabs[tabId];
  const pageUrl = !preview ? (opened?.url ?? url) : opened ? tabDestination(opened) : url;
  usePluginPages.setState((p) => {
    const contexts = { ...p.contexts };
    if (context) contexts[tabId] = { plugin: name, approved, pageUrl, context };
    else delete contexts[tabId];
    return { contexts };
  });
  return tabId;
}

