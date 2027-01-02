use std::collections::{HashMap, HashSet};

use gpui::{App, ElementId, Entity, Window};
use state::bookmarks::BookmarkNode;
use state::{BookmarkId, TabId, WindowId};

use super::{BookmarksPage, BookmarksUi};
use crate::pages::shell::search_field;
use crate::primitives::text_input::TextInput;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RememberedTab {
    pub(super) window: WindowId,
    pub(super) folder: Option<BookmarkId>,
    pub(super) expanded: HashSet<BookmarkId>,
    pub(super) seeded: bool,
    pub(super) query: String,
    pub(super) url_query: String,
}

thread_local! {
    static TAB_VIEW: std::cell::RefCell<HashMap<TabId, RememberedTab>> =
        std::cell::RefCell::new(HashMap::new());
}

fn remembered_tab(tab: &TabId) -> Option<RememberedTab> {
    TAB_VIEW.with_borrow(|all| all.get(tab).cloned())
}

pub(super) fn remember_tab(tab: &TabId, window: &WindowId, ui: &BookmarksUi, query: &str) {
    TAB_VIEW.with_borrow_mut(|all| {
        if let Some(existing) = all.get_mut(tab)
            && existing.window == *window
            && existing.folder == ui.folder
            && existing.seeded == ui.seeded
            && existing.query == query
            && existing.url_query == ui.url_query
            && existing.expanded == ui.expanded
        {
            return;
        }
        all.insert(
            tab.clone(),
            RememberedTab {
                window: window.clone(),
                folder: ui.folder.clone(),
                expanded: ui.expanded.clone(),
                seeded: ui.seeded,
                query: query.to_owned(),
                url_query: ui.url_query.clone(),
            },
        );
    });
}

pub(crate) fn sync_windows(state: &state::BrowserState) {
    TAB_VIEW.with_borrow_mut(|all| {
        all.retain(|tab, entry| match state.tab(tab.as_str()) {
            Some(live) => {
                if entry.window != live.window_id {
                    entry.window = live.window_id.clone();
                }
                true
            }
            None => false,
        });
    });
}

pub(crate) fn forget_window(window: &WindowId) {
    TAB_VIEW.with_borrow_mut(|all| {
        all.retain(|_, entry| &entry.window != window);
    });
}

#[cfg(test)]
pub(crate) fn kept_for(window: &WindowId) -> Vec<(&'static str, usize)> {
    vec![(
        "bookmarks::TAB_VIEW",
        TAB_VIEW.with_borrow(|all| all.values().filter(|entry| &entry.window == window).count()),
    )]
}

#[cfg(test)]
pub(crate) fn remembers_tab(tab: &TabId) -> bool {
    TAB_VIEW.with_borrow(|all| all.contains_key(tab))
}

pub(super) fn mount_page(
    page: &BookmarksPage,
    window: &mut Window,
    cx: &mut App,
) -> (Entity<TextInput>, Entity<BookmarksUi>, String) {
    let saved = remembered_tab(&page.tab);
    let initial_search = match &saved {
        Some(saved) if saved.url_query == page.initial_query => saved.query.as_str(),
        _ => page.initial_query.as_str(),
    };
    let search = search_field(
        format!("bookmarks-search:{}", page.tab),
        "Search bookmarks",
        initial_search,
        &page.p,
        window,
        cx,
    );
    let ui = window.use_keyed_state(
        ElementId::Name(format!("bookmarks-ui:{}", page.tab).into()),
        cx,
        |_, cx| BookmarksUi::from_remembered(saved.as_ref(), &page.initial_query, cx),
    );
    if ui.read(cx).url_query != page.initial_query {
        let next_query = page.initial_query.clone();
        search.update(cx, |input, cx| {
            input.set_text(next_query.clone(), false, cx)
        });
        ui.update(cx, |ui, _| {
            ui.url_query = next_query;
            ui.selection.clear();
        });
    }
    let query = search.read(cx).text().to_owned();
    if let Some(tree) = page.tree.as_deref() {
        ui.update(cx, |ui, _| {
            if !ui.seeded {
                ui.seeded = true;
                ui.expanded.insert(tree.bar());
                ui.expanded.insert(tree.other());
            } else if ui
                .expanded
                .iter()
                .any(|id| !matches!(tree.get(id.as_str()), Some(BookmarkNode::Folder { .. })))
            {
                ui.expanded.retain(|id| {
                    matches!(tree.get(id.as_str()), Some(BookmarkNode::Folder { .. }))
                });
            }
            let exists = ui
                .folder
                .as_ref()
                .is_some_and(|f| matches!(tree.get(f.as_str()), Some(BookmarkNode::Folder { .. })));
            if !exists {
                ui.folder = Some(tree.bar());
                ui.selection.clear();
            }
            if ui.query_seen != query {
                ui.query_seen = query.clone();
                ui.selection.clear();
            }
        });
    }
    remember_tab(&page.tab, &page.window, ui.read(cx), &query);
    (search, ui, query)
}
