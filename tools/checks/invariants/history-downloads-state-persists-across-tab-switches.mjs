import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read, ui } from "../../../scripts/lib/gpui-source.mjs";

function historyAndDownloadsPersist(history, downloads, memory) {
  const historyImpl = history.indexOf("impl RenderOnce for HistoryPage");
  const downloadsImpl = downloads.indexOf("impl RenderOnce for DownloadsPage");
  if (historyImpl < 0 || downloadsImpl < 0) return false;
  const historyRender = functionBody(history.slice(historyImpl), "render") ?? "";
  const downloadsRender = functionBody(downloads.slice(downloadsImpl), "render") ?? "";
  const mountHistory = functionBody(memory, "mount_history_ui") ?? "";
  const mountDownloads = functionBody(memory, "mount_downloads_ui") ?? "";
  const syncWindows = functionBody(memory, "sync_windows") ?? "";
  const forgetWindow = functionBody(memory, "forget_window") ?? "";
  return (
    /\btab_search_memory::mount_history_ui\s*\(/.test(historyRender) &&
    !/\bvirtual_list::forget\s*\(/.test(history) &&
    /\btab_search_memory::mount_downloads_ui\s*\(/.test(downloadsRender) &&
    !/\bvirtual_list::forget\s*\(/.test(downloads) &&
    /\binitial_query\s*\(\s*SearchPage::History\b/.test(mountHistory) &&
    /\bremember\s*\(\s*SearchPage::History\b/.test(mountHistory) &&
    /\binitial_query\s*\(\s*SearchPage::Downloads\b/.test(mountDownloads) &&
    /\bremember\s*\(\s*SearchPage::Downloads\b/.test(mountDownloads) &&
    syncWindows.length > 0 &&
    forgetWindow.length > 0
  );
}

test("history and downloads pages persist search query and scroll position across tab switches and clean up on close (#20871)", () => {
  const history = production(read(`${ui}/pages/history.rs`));
  const downloads = production(read(`${ui}/pages/downloads.rs`));
  const memory = production(read(`${ui}/pages/tab_search_memory.rs`));
  assert.equal(historyAndDownloadsPersist(history, downloads, memory), true);

  const forget = production(read(`${ui}/window/forget.rs`));
  const forgetTabs = functionBody(forget, "forget_closed_tabs") ?? "";
  const forgetWin = functionBody(forget, "forget_window") ?? "";
  assert.match(forgetTabs, /\bcrate::pages::tab_search_memory::sync_windows\s*\(\s*state\s*\)/);
  assert.match(forgetWin, /\bcrate::pages::tab_search_memory::forget_window\s*\(\s*window\s*\)/);

  const browserWindow = production(read(`${ui}/window/browser_window.rs`));
  const applyStore = functionBody(browserWindow, "apply_store") ?? "";
  const syncAt = applyStore.indexOf("crate::pages::tab_search_memory::sync_windows(&self.state)");
  const releaseAt = applyStore.indexOf("self.release(cx);");
  assert.ok(syncAt >= 0 && releaseAt > syncAt);

  const windowNew = functionBody(browserWindow, "new") ?? "";
  assert.match(windowNew, /\bcrate::pages::tab_search_memory::sync_windows\s*\(\s*&state\s*\)/);

  const windowRelease = functionBody(browserWindow, "release") ?? "";
  const releaseSyncAt = windowRelease.indexOf("crate::pages::tab_search_memory::sync_windows(");
  const releaseForgetAt = windowRelease.indexOf("crate::window::forget::forget_window(");
  assert.ok(releaseSyncAt >= 0 && releaseForgetAt > releaseSyncAt);
});

test("the history/downloads persistence check rejects forgetting virtual_list on init", () => {
  const brokenHistory = `
impl HistoryUi {
    fn new() { virtual_list::forget(&list_key); }
}
impl RenderOnce for HistoryPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (ui, search, query) = super::tab_search_memory::mount_history_ui(&self.tab, &self.window, &self.url_query, &p, window, cx);
        ui
    }
}
`;
  const fixedHistory = `
impl RenderOnce for HistoryPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (ui, search, query) = super::tab_search_memory::mount_history_ui(&self.tab, &self.window, &self.url_query, &p, window, cx);
        ui
    }
}
`;
  const brokenDownloads = `
impl RenderOnce for DownloadsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        virtual_list::forget(&forget_key);
        let (ui, search, query) = super::tab_search_memory::mount_downloads_ui(&self.tab, &self.window, &p, window, cx);
        ui
    }
}
`;
  const fixedDownloads = `
impl RenderOnce for DownloadsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (ui, search, query) = super::tab_search_memory::mount_downloads_ui(&self.tab, &self.window, &p, window, cx);
        ui
    }
}
`;
  const fixedMemory = `
pub(super) fn mount_history_ui() {
    let _ = initial_query(SearchPage::History, &tab, &url_query);
    remember(SearchPage::History, tab, window_id, &query, url_query, writer);
}
pub(super) fn mount_downloads_ui() {
    let _ = initial_query(SearchPage::Downloads, &tab, "");
    remember(SearchPage::Downloads, tab, window_id, &query, "", writer);
}
pub(crate) fn sync_windows() {}
pub(crate) fn forget_window() {}
`;
  assert.equal(historyAndDownloadsPersist(brokenHistory, fixedDownloads, fixedMemory), false);
  assert.equal(historyAndDownloadsPersist(fixedHistory, brokenDownloads, fixedMemory), false);
  assert.equal(historyAndDownloadsPersist(fixedHistory, fixedDownloads, fixedMemory), true);
});
