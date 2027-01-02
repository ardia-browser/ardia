import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read, ui } from "../../../scripts/lib/gpui-source.mjs";

function bookmarksPagePersists(bookmarks, viewMemory) {
  const implAt = bookmarks.indexOf("impl RenderOnce for BookmarksPage");
  if (implAt < 0) return false;
  const render = functionBody(bookmarks.slice(implAt), "render") ?? "";
  const ctxAt = bookmarks.indexOf("impl PageCtx");
  const openFolder = ctxAt >= 0 ? (functionBody(bookmarks.slice(ctxAt), "open_folder") ?? "") : "";
  const folderTree = functionBody(bookmarks, "folder_tree") ?? "";
  const mountPage = functionBody(viewMemory, "mount_page") ?? "";
  const syncWindows = functionBody(viewMemory, "sync_windows") ?? "";
  const forgetWindow = functionBody(viewMemory, "forget_window") ?? "";
  const keyedAt = mountPage.indexOf("use_keyed_state(");
  const lazyAt = mountPage.indexOf("with_remembered(&page.tab");
  return (
    /\bview_memory::mount_page\s*\(/.test(render) &&
    !/\bBookmarksUi::new\s*\(/.test(bookmarks) &&
    /\bview_memory::remember_tab\s*\(/.test(openFolder) &&
    /\bview_memory::remember_tab\s*\(/.test(folderTree) &&
    !/\bvirtual_list::forget\s*\(/.test(bookmarks) &&
    keyedAt >= 0 &&
    lazyAt > keyedAt &&
    !/\bremembered_tab\s*\(/.test(mountPage) &&
    /\btake_stale_remembered\s*\(\s*&page\.tab\s*,\s*ui\.entity_id\(\)\s*\)/.test(mountPage) &&
    /\bBookmarksUi::from_remembered\s*\(/.test(mountPage) &&
    /\bremember_tab\s*\(/.test(mountPage) &&
    syncWindows.length > 0 &&
    forgetWindow.length > 0
  );
}

test("bookmarks page persists open folder and expanded tree across tab switches and cleans up on close (#20830)", () => {
  const bookmarks = production(read(`${ui}/pages/bookmarks.rs`));
  const viewMemory = production(read(`${ui}/pages/bookmarks/view_memory.rs`));
  assert.equal(bookmarksPagePersists(bookmarks, viewMemory), true);

  const forget = production(read(`${ui}/window/forget.rs`));
  const forgetTabs = functionBody(forget, "forget_closed_tabs") ?? "";
  const forgetWin = functionBody(forget, "forget_window") ?? "";
  assert.match(forgetTabs, /\bcrate::pages::bookmarks::sync_windows\s*\(\s*state\s*\)/);
  assert.match(forgetWin, /\bcrate::pages::bookmarks::forget_window\s*\(\s*window\s*\)/);

  const window = production(read(`${ui}/window/browser_window.rs`));
  const applyStore = functionBody(window, "apply_store") ?? "";
  const syncAt = applyStore.indexOf("crate::pages::bookmarks::sync_windows(&self.state)");
  const releaseAt = applyStore.indexOf("self.release(cx);");
  assert.ok(syncAt >= 0 && releaseAt > syncAt);
});

test("the bookmarks persistence check rejects an unremembered BookmarksUi", () => {
  const brokenPage = `
impl PageCtx {
    pub fn open_folder(&self) {
        view_memory::remember_tab(&self.tab, &self.window, ui, "");
    }
}
impl RenderOnce for BookmarksPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ui = window.use_keyed_state("k", cx, |_, cx| BookmarksUi::new(cx));
        ui
    }
}
fn folder_tree() {
    view_memory::remember_tab(&toggle.tab, &toggle.window, ui, &query);
}
`;
  const fixedPage = `
impl PageCtx {
    pub fn open_folder(&self) {
        view_memory::remember_tab(&self.tab, &self.window, ui, "");
    }
}
impl RenderOnce for BookmarksPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (search, ui, query) = view_memory::mount_page(&self, window, cx);
        ui
    }
}
fn folder_tree() {
    view_memory::remember_tab(&toggle.tab, &toggle.window, ui, &query);
}
`;
  const brokenMemory = `
pub(super) fn mount_page(page: &BookmarksPage, window: &mut Window, cx: &mut App) {
    let ui = window.use_keyed_state("k", cx, |_, cx| BookmarksUi::from_remembered(None, "", cx));
    let _ = ui;
}
pub(crate) fn sync_windows() {}
pub(crate) fn forget_window() {}
`;
  const eagerMemory = `
pub(super) fn mount_page(page: &BookmarksPage, window: &mut Window, cx: &mut App) {
    let saved = with_remembered(&page.tab, |s| s.cloned());
    let ui = window.use_keyed_state("k", cx, |_, cx| BookmarksUi::from_remembered(saved.as_ref(), "", cx));
    if let Some(saved) = take_stale_remembered(&page.tab, ui.entity_id()) {
        let _ = saved;
    }
    remember_tab(&page.tab, &page.window, ui.entity_id(), ui.read(cx), &query);
}
pub(crate) fn sync_windows() {}
pub(crate) fn forget_window() {}
`;
  const noStaleReloadMemory = `
pub(super) fn mount_page(page: &BookmarksPage, window: &mut Window, cx: &mut App) {
    let ui = window.use_keyed_state("k", cx, |_, cx| {
        with_remembered(&page.tab, |saved| BookmarksUi::from_remembered(saved, "", cx))
    });
    remember_tab(&page.tab, &page.window, ui.entity_id(), ui.read(cx), &query);
}
pub(crate) fn sync_windows() {}
pub(crate) fn forget_window() {}
`;
  const fixedMemory = `
pub(super) fn mount_page(page: &BookmarksPage, window: &mut Window, cx: &mut App) {
    let ui = window.use_keyed_state("k", cx, |_, cx| {
        with_remembered(&page.tab, |saved| BookmarksUi::from_remembered(saved, "", cx))
    });
    if let Some(saved) = take_stale_remembered(&page.tab, ui.entity_id()) {
        let _ = saved;
    }
    remember_tab(&page.tab, &page.window, ui.entity_id(), ui.read(cx), &query);
}
pub(crate) fn sync_windows() {}
pub(crate) fn forget_window() {}
`;
  assert.equal(bookmarksPagePersists(brokenPage, fixedMemory), false);
  assert.equal(bookmarksPagePersists(fixedPage, brokenMemory), false);
  assert.equal(bookmarksPagePersists(fixedPage, eagerMemory), false);
  assert.equal(bookmarksPagePersists(fixedPage, noStaleReloadMemory), false);
  assert.equal(bookmarksPagePersists(fixedPage, fixedMemory), true);
});
