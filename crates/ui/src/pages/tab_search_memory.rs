use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{App, AppContext, Context, ElementId, Entity, EntityId, SharedString, Window, px};
use state::{TabId, WindowId};

use super::downloads::{DownloadsUi, recheck_files};
use super::history::HistoryUi;
use crate::look::Palette;
use crate::primitives::text_input::{InputEvent, InputStyle, TextInput};
use crate::primitives::virtual_list;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum SearchPage {
    History,
    Downloads,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RememberedSearch {
    window: WindowId,
    query: String,
    url_query: String,
    writer: Option<EntityId>,
}

impl RememberedSearch {
    fn resolve(&self, url_query: &str) -> (String, String, bool) {
        if self.url_query == url_query {
            (self.query.clone(), self.url_query.clone(), false)
        } else {
            (
                url_query.to_owned(),
                url_query.to_owned(),
                self.query != url_query,
            )
        }
    }
}

thread_local! {
    static TAB_VIEW: RefCell<HashMap<(SearchPage, TabId), RememberedSearch>> =
        RefCell::new(HashMap::new());
}

fn initial_query(page: SearchPage, tab: &TabId, url_query: &str) -> (String, String, bool) {
    TAB_VIEW.with_borrow(|all| match all.get(&(page, tab.clone())) {
        Some(saved) => saved.resolve(url_query),
        None => (url_query.to_owned(), url_query.to_owned(), false),
    })
}

fn sync_retained(
    page: SearchPage,
    tab: &TabId,
    url_query: &str,
    writer: EntityId,
) -> Option<(String, String, bool)> {
    TAB_VIEW.with_borrow(|all| {
        let saved = all.get(&(page, tab.clone()))?;
        (saved.writer != Some(writer)).then(|| saved.resolve(url_query))
    })
}

pub(super) fn remember(
    page: SearchPage,
    tab: &TabId,
    window: &WindowId,
    query: &str,
    url_query: &str,
    writer: EntityId,
) {
    TAB_VIEW.with_borrow_mut(|all| {
        let key = (page, tab.clone());
        if let Some(existing) = all.get_mut(&key) {
            if existing.window == *window
                && existing.query == query
                && existing.url_query == url_query
                && existing.writer == Some(writer)
            {
                return;
            }
            existing.window = window.clone();
            existing.query.clear();
            existing.query.push_str(query);
            existing.url_query.clear();
            existing.url_query.push_str(url_query);
            existing.writer = Some(writer);
            return;
        }
        all.insert(
            key,
            RememberedSearch {
                window: window.clone(),
                query: query.to_owned(),
                url_query: url_query.to_owned(),
                writer: Some(writer),
            },
        );
    });
}

pub(super) fn new_search_input<T: 'static>(
    placeholder: &'static str,
    initial: String,
    p: &Palette,
    cx: &mut Context<T>,
) -> Entity<TextInput> {
    let style = InputStyle::palette(p);
    cx.new(|cx| {
        let mut input = TextInput::new(placeholder, cx);
        input.set_style(style, cx);
        if !initial.is_empty() {
            input.set_text(initial, false, cx);
        }
        input
    })
}

pub(super) fn subscribe_history_search(
    search: &Entity<TextInput>,
    tab: &TabId,
    cx: &mut Context<HistoryUi>,
) {
    let tab_for_sub = tab.clone();
    cx.subscribe(
        search,
        move |ui, search, event: &InputEvent, cx| match event {
            InputEvent::Changed { .. } => {
                let query = search.read(cx).text().to_owned();
                let url_q = ui.url_query.as_deref().unwrap_or("");
                remember(
                    SearchPage::History,
                    &tab_for_sub,
                    &ui.window,
                    &query,
                    url_q,
                    cx.entity_id(),
                );
                cx.notify();
            }
            InputEvent::Cancel if !ui.selection.selected.is_empty() => ui.clear_selection(cx),
            _ => {}
        },
    )
    .detach();
}

pub(super) fn mount_history_ui(
    tab: &TabId,
    window_id: &WindowId,
    url_query: &str,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> (Entity<HistoryUi>, Entity<TextInput>, String) {
    let mut created = false;
    let p_init = *p;
    let ui = window.use_keyed_state(
        ElementId::Name(SharedString::from(format!("history-ui:{tab}"))),
        cx,
        {
            let (tab, owner, url_query) = (tab.clone(), window_id.clone(), url_query.to_owned());
            let created = &mut created;
            move |_, cx| {
                *created = true;
                let (initial, remembered_url, reset_scroll) =
                    initial_query(SearchPage::History, &tab, &url_query);
                HistoryUi::from_remembered(
                    &p_init,
                    &tab,
                    &owner,
                    initial,
                    remembered_url,
                    reset_scroll,
                    cx,
                )
            }
        },
    );
    let writer = ui.entity_id();
    let search = ui.read(cx).search.clone();
    if ui.read(cx).window != *window_id {
        let next = window_id.clone();
        ui.update(cx, |ui, _| ui.window = next);
    }
    if !created
        && let Some((next_query, next_url, reset_scroll)) =
            sync_retained(SearchPage::History, tab, url_query, writer)
    {
        search.update(cx, |input, cx| input.set_text(next_query, false, cx));
        ui.update(cx, |ui, _| {
            ui.url_query = Some(next_url);
            ui.last_query = None;
            if reset_scroll {
                ui.scroll.set_offset(gpui::point(px(0.0), px(0.0)));
            }
        });
    }
    if ui.read(cx).url_query.as_deref() != Some(url_query) {
        let next = url_query.to_owned();
        search.update(cx, |input, cx| input.set_text(next.clone(), false, cx));
        ui.update(cx, |ui, _| ui.url_query = Some(next));
    }
    let query = search.read(cx).text().to_owned();
    remember(
        SearchPage::History,
        tab,
        window_id,
        &query,
        url_query,
        writer,
    );
    (ui, search, query)
}

pub(super) fn mount_downloads_ui(
    tab: &TabId,
    window_id: &WindowId,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> (Entity<DownloadsUi>, Entity<TextInput>, String) {
    let mut created = false;
    let p_init = *p;
    let ui = window.use_keyed_state(
        ElementId::Name(SharedString::from(format!("downloads-ui:{tab}"))),
        cx,
        {
            let (tab, owner) = (tab.clone(), window_id.clone());
            let created = &mut created;
            move |_, cx| {
                *created = true;
                recheck_files();
                let (initial, _, _) = initial_query(SearchPage::Downloads, &tab, "");
                let search = new_search_input("Search downloads", initial, &p_init, cx);
                let tab_for_sub = tab.clone();
                cx.subscribe(
                    &search,
                    move |ui: &mut DownloadsUi, search, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Changed { .. }) {
                            let query = search.read(cx).text().to_owned();
                            remember(
                                SearchPage::Downloads,
                                &tab_for_sub,
                                &ui.window,
                                &query,
                                "",
                                cx.entity_id(),
                            );
                            cx.notify();
                        }
                    },
                )
                .detach();
                DownloadsUi::from_remembered(search, owner)
            }
        },
    );
    let writer = ui.entity_id();
    let search = ui.read(cx).search.clone();
    if ui.read(cx).window != *window_id {
        let next = window_id.clone();
        ui.update(cx, |ui, _| ui.window = next);
    }
    if !created
        && let Some((next_query, _, _)) = sync_retained(SearchPage::Downloads, tab, "", writer)
    {
        search.update(cx, |input, cx| input.set_text(next_query, false, cx));
    }
    let query = search.read(cx).text().to_owned();
    remember(SearchPage::Downloads, tab, window_id, &query, "", writer);
    (ui, search, query)
}

pub(crate) fn sync_windows(state: &state::BrowserState) {
    let mut moved_history = Vec::new();
    let mut moved_downloads = Vec::new();
    let mut closed_lists = Vec::new();
    TAB_VIEW.with_borrow_mut(|all| {
        all.retain(|(page, tab), entry| match state.tab(tab.as_str()) {
            Some(live) => {
                if entry.window != live.window_id {
                    match page {
                        SearchPage::History => moved_history.push((
                            format!("history-page:{tab}"),
                            live.window_id.as_str().to_owned(),
                        )),
                        SearchPage::Downloads => moved_downloads.push((
                            format!("downloads-page:{}:{tab}", entry.window),
                            format!("downloads-page:{}:{tab}", live.window_id),
                        )),
                    }
                    entry.window = live.window_id.clone();
                }
                true
            }
            None => {
                closed_lists.push(match page {
                    SearchPage::History => format!("history-page:{tab}"),
                    SearchPage::Downloads => format!("downloads-page:{}:{tab}", entry.window),
                });
                false
            }
        });
    });
    for (key, owner) in moved_history {
        if virtual_list::holds(&key) {
            let _ = virtual_list::owned_scroll_handle(key, &owner);
        }
    }
    for (old_key, new_key) in moved_downloads {
        if virtual_list::holds(&old_key) {
            let offset = virtual_list::scroll_handle(old_key.clone()).offset();
            virtual_list::forget(&old_key);
            if offset.x != px(0.0) || offset.y != px(0.0) {
                virtual_list::scroll_handle(new_key).set_offset(offset);
            }
        }
    }
    for key in closed_lists {
        virtual_list::forget(&key);
    }
}

pub(crate) fn forget_window(window: &WindowId) {
    TAB_VIEW.with_borrow_mut(|all| all.retain(|_, entry| &entry.window != window));
}

#[cfg(test)]
pub(crate) fn kept_for(window: &WindowId) -> Vec<(&'static str, usize)> {
    vec![(
        "pages::tab_search_memory::TAB_VIEW",
        TAB_VIEW.with_borrow(|all| all.values().filter(|entry| &entry.window == window).count()),
    )]
}

#[cfg(test)]
pub(crate) fn remembers_history(tab: &TabId) -> bool {
    TAB_VIEW.with_borrow(|all| all.contains_key(&(SearchPage::History, tab.clone())))
}

#[cfg(test)]
pub(crate) fn remembers_downloads(tab: &TabId) -> bool {
    TAB_VIEW.with_borrow(|all| all.contains_key(&(SearchPage::Downloads, tab.clone())))
}
