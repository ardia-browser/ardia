use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use ardia_state::history::{History, HistoryEntry};
use ardia_state::settings::LibraryView;
use ardia_state::{Action, ProfileId};
use gpui::{
    AnyElement, IntoElement, Modifiers, ParentElement, SharedString, Styled, div, prelude::*,
};

use crate::library::items::{SearchIndex, SearchMemo, history_key, refined_search, searched};
use crate::library::model::{LibraryUi, Section};
use crate::library::panel::{
    Body, FAVICON, Listed, Opener, ROW_BUTTON, Slot, day_header, empty_state, empty_title, listed,
    row_shell, scrolled_list, today, two_lines, virtual_items,
};
use crate::msg::Msg;
use crate::pages::history_model::host_label;
use crate::pages::links::{OpenMode, open_mode_for, open_url};
use crate::primitives::controls::IconButton;
use crate::primitives::favicon::{Favicon, favicon_of, render_favicon, resolve_favicon};
use crate::primitives::icons::Icon;
use crate::primitives::virtual_list::{self, virtual_list};
use crate::scale::px;
use crate::window::chrome::Chrome;

struct Memo {
    history: Option<Arc<History>>,
    index: Option<SearchIndex>,
    all: Rc<[HistoryEntry]>,
    search: Option<Arc<SearchMemo>>,
    day: i64,
    listed: Listed<HistoryEntry>,
}

thread_local! {
    static MEMOS: RefCell<HashMap<String, Memo>> = RefCell::new(HashMap::new());
}

fn same_history(a: Option<&Arc<History>>, b: Option<&Arc<History>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn time_of(entry: &HistoryEntry) -> Option<i64> {
    (entry.last_visit > 0).then_some(entry.last_visit)
}

pub fn shown_entries(
    window: &str,
    history: Option<&Arc<History>>,
    query: &str,
    now: i64,
) -> Listed<HistoryEntry> {
    let day = today(now);
    MEMOS.with(|cell| {
        let mut memos = cell.borrow_mut();
        let fresh = memos
            .get(window)
            .is_some_and(|memo| same_history(memo.history.as_ref(), history) && memo.day == day);
        if !fresh {
            let all: Rc<[HistoryEntry]> = history
                .map(|history| history.entries().cloned().collect::<Vec<_>>())
                .unwrap_or_default()
                .into();
            let listed = listed(all.to_vec(), now, time_of, history_key);
            memos.insert(
                window.to_owned(),
                Memo {
                    history: history.cloned(),
                    index: None,
                    all,
                    search: None,
                    day,
                    listed,
                },
            );
        }
        let Some(memo) = memos.get_mut(window) else {
            return listed(Vec::new(), now, time_of, history_key);
        };
        let wanted = crate::pages::history_model::query_words(query).join(" ");
        let current = memo.search.as_ref().map_or("", |search| search.query());
        if current != wanted {
            let all = Rc::clone(&memo.all);
            let index = memo.index.get_or_insert_with(|| SearchIndex::of(&all));
            let search = refined_search(memo.search.as_ref(), index, query);
            let found = searched(&all, &search);
            memo.listed = listed(found, now, time_of, history_key);
            memo.search = Some(search);
        }
        memo.listed.clone()
    })
}

pub fn forget_window(window: &str) {
    MEMOS.with(|cell| cell.borrow_mut().remove(window));
}

fn profile_of(c: &Chrome) -> Option<ProfileId> {
    crate::library::folder::owning_profile(c.state, c.window.id.as_str())
}

fn open_entry(
    c: &Chrome,
    url: String,
) -> impl Fn(Modifiers, &mut gpui::Window, &mut gpui::App) + 'static {
    let host = Arc::clone(c.host);
    let window = c.window.id.clone();
    let active = c.active.map(|tab| tab.id.clone());
    move |modifiers, _, _| {
        let mode = open_mode_for(modifiers.platform, modifiers.shift, modifiers.alt, false);
        match active.as_ref() {
            Some(tab) => open_url(&host, &window, tab, &url, mode),
            None => {
                let _ = host.store().dispatch(Action::NewTab {
                    window: window.clone(),
                    tab: ardia_state::NewTab {
                        url: Some(url.clone()),
                        background: mode == OpenMode::Background,
                        ..ardia_state::NewTab::default()
                    },
                });
            }
        }
    }
}

fn shown_favicon_of(c: &Chrome, entry: &HistoryEntry, profile: Option<&ProfileId>) -> Favicon {
    let host_name = host_label(&entry.url);
    profile.map_or_else(
        || favicon_of(&entry.url, entry.favicon.as_deref(), None, &host_name),
        |profile| match crate::library::icon_cache::page_favicon(
            c.host.as_ref(),
            profile,
            &entry.url,
        ) {
            Some(image) => Favicon::Image(image),
            None => resolve_favicon(
                favicon_of(&entry.url, entry.favicon.as_deref(), None, &host_name),
                c.host.as_ref(),
                profile,
            ),
        },
    )
}

fn remove_button(c: &Chrome, key: &SharedString, remove: Msg) -> AnyElement {
    let p = *c.p;
    IconButton::new(
        SharedString::from(format!("library-history-remove:{key}")),
        Icon::XMark,
        &p,
    )
    .square(ROW_BUTTON, 6.0)
    .glyph(12.0)
    .tooltip("Remove from History", &p)
    .label("Remove from History")
    .on_click(c.emit.click(remove))
    .into_any_element()
}

fn card(
    c: &Chrome,
    entry: &HistoryEntry,
    profile: Option<&ProfileId>,
    owner: Option<ProfileId>,
    tile: f32,
    lit: bool,
) -> AnyElement {
    let p = *c.p;
    let host_name = host_label(&entry.url);
    let title = if entry.title.trim().is_empty() {
        entry.url.clone()
    } else {
        entry.title.clone()
    };
    let favicon = shown_favicon_of(c, entry, profile);
    let key = crate::library::panel::slot_key(&history_key(entry));
    let id = SharedString::from(format!("library-history-card:{key}"));
    let group = SharedString::from(format!("{id}:group"));
    let open = open_entry(c, entry.url.clone());
    let remove = profile.cloned().map(|profile| {
        Msg::Store(Action::RemoveHistoryPages {
            profile,
            urls: vec![entry.url.clone()],
        })
    });
    let face = render_favicon(&favicon, crate::library::cards::FAVICON, &p).into_any_element();
    let shell = crate::library::cards::card(
        c,
        id,
        SharedString::from(crate::library::views::owned_label(
            c.state,
            title.clone(),
            owner.as_ref(),
        )),
        (tile, crate::library::cards::face_height(tile)),
        lit,
        face,
        Some(crate::library::cards::CardText {
            title: SharedString::from(title),
            subtitle: SharedString::from(host_name),
            subtitle_color: p.text_secondary,
            muted: false,
        }),
    )
    .on_click(move |event, window, cx| open(event.modifiers(), window, cx))
    .map(|this| {
        crate::library::item_menu::with_menu(
            this,
            crate::library::item_menu::quieting(
                c,
                &crate::library::items::history_key(entry),
                crate::library::item_menu::visit_menu(
                    c,
                    entry,
                    owner.clone().or_else(|| profile.cloned()),
                ),
            ),
        )
    })
    .children(owner.as_ref().and_then(|owner| {
        crate::library::views::profile_badge(c, owner, crate::library::views::BadgePlace::Card)
    }))
    .when_some(remove, |this, remove| {
        this.child(crate::library::cards::corner(
            remove_button(c, &key, remove),
            lit,
            group,
        ))
    });
    let entry = entry.clone();
    crate::library::details::attach(shell, c, &history_key(&entry), move || {
        let icon = render_favicon(&favicon, crate::library::details::ICON, c.p).into_any_element();
        crate::library::details::visit_card(c, &entry, icon)
    })
    .into_any_element()
}

fn row(
    c: &Chrome,
    entry: &HistoryEntry,
    profile: Option<&ProfileId>,
    owner: Option<ProfileId>,
    lit: bool,
) -> AnyElement {
    let p = *c.p;
    let host_name = host_label(&entry.url);
    let title = if entry.title.trim().is_empty() {
        entry.url.clone()
    } else {
        entry.title.clone()
    };
    let shown_favicon = profile.map_or_else(
        || favicon_of(&entry.url, entry.favicon.as_deref(), None, &host_name),
        |profile| match crate::library::icon_cache::page_favicon(
            c.host.as_ref(),
            profile,
            &entry.url,
        ) {
            Some(image) => Favicon::Image(image),
            None => resolve_favicon(
                favicon_of(&entry.url, entry.favicon.as_deref(), None, &host_name),
                c.host.as_ref(),
                profile,
            ),
        },
    );
    let key = crate::library::panel::slot_key(&history_key(entry));
    let group = SharedString::from(format!("library-history-row:{key}"));
    let open = open_entry(c, entry.url.clone());
    let remove = profile.cloned().map(|profile| {
        Msg::Store(Action::RemoveHistoryPages {
            profile,
            urls: vec![entry.url.clone()],
        })
    });
    let card_favicon = shown_favicon.clone();
    let card_entry = entry.clone();
    let row = row_shell(
        c,
        SharedString::from(format!("library-history:{key}")),
        SharedString::from(crate::library::views::owned_label(
            c.state,
            title.clone(),
            owner.as_ref(),
        )),
        lit,
    )
    .group(group.clone())
    .on_click(move |event, window, cx| open(event.modifiers(), window, cx))
    .map(|this| {
        crate::library::item_menu::with_menu(
            this,
            crate::library::item_menu::quieting(
                c,
                &crate::library::items::history_key(entry),
                crate::library::item_menu::visit_menu(
                    c,
                    entry,
                    owner.clone().or_else(|| profile.cloned()),
                ),
            ),
        )
    })
    .child(
        div()
            .flex_none()
            .relative()
            .w(px(crate::library::panel::FILE_ICON))
            .h(px(FAVICON))
            .flex()
            .justify_center()
            .child(render_favicon(&shown_favicon, FAVICON, &p))
            .children(owner.and_then(|owner| {
                crate::library::views::profile_badge(
                    c,
                    &owner,
                    crate::library::views::BadgePlace::Row,
                )
            })),
    )
    .child(two_lines(
        c,
        SharedString::from(title),
        SharedString::from(host_name),
        p.text_secondary,
        false,
        None,
    ))
    .when_some(remove, |this, remove| {
        this.child(
            div()
                .flex_none()
                .w(px(ROW_BUTTON))
                .when(!lit, |this| {
                    this.hidden().group_hover(group, |style| style.flex())
                })
                .child(
                    IconButton::new(
                        SharedString::from(format!("library-history-remove:{key}")),
                        Icon::XMark,
                        &p,
                    )
                    .symbol_name("xmark.circle.fill")
                    .color(p.text_tertiary)
                    .square(ROW_BUTTON, 6.0)
                    .glyph(12.0)
                    .tooltip("Remove from History", &p)
                    .label("Remove from History")
                    .on_click(c.emit.click(remove)),
                ),
        )
    });
    crate::library::details::attach(row, c, &history_key(&card_entry), move || {
        let icon =
            render_favicon(&card_favicon, crate::library::details::ICON, c.p).into_any_element();
        crate::library::details::visit_card(c, &card_entry, icon)
    })
    .into_any_element()
}

pub fn body(c: &Chrome, ui: &LibraryUi) -> Body {
    let profile = profile_of(c);
    let scope = crate::library::views::scope_of(c.state, c.window.id.as_str(), ui);
    let profile = scope.filter.clone().or(profile);
    let merged = scope.merged && scope.filter.is_none();
    let scoped = crate::library::views::scoped_history(c, ui, profile.clone());
    let history = scoped.as_ref();
    let window = c.window.id.as_str();
    let now = crate::sidebar::motion_clock::now_ms();
    let shown = shown_entries(window, history, &ui.query, now);
    let keys = Rc::clone(&shown.keys);
    let opener: Opener = {
        let items = Rc::clone(&shown.items);
        let host = Arc::clone(c.host);
        let window_id = c.window.id.clone();
        let active = c.active.map(|tab| tab.id.clone());
        Rc::new(move |at, _, _| {
            let (Some(entry), Some(tab)) = (items.get(at), active.as_ref()) else {
                return;
            };
            open_url(&host, &window_id, tab, &entry.url, OpenMode::Current);
        })
    };
    if shown.items.is_empty() {
        return Body::still(empty_state(
            c,
            empty_title(Section::History, !ui.query.is_empty()),
            None,
        ));
    }
    let list = crate::library::panel::list_key(window, Section::History);
    let handle = virtual_list::owned_scroll_handle(list.clone(), window);
    let cursor = ui.cursor.clone();
    if crate::library::views::shown_view(c.state, Section::History) == LibraryView::Cards {
        let panel = crate::library::panel::panel_width(c, ui);
        let tile = crate::library::panel::tile_side(panel);
        let height = crate::library::cards::text_card_height(tile);
        let rows =
            crate::library::panel::card_grid(list, &handle, &shown, height).render(|at, _| {
                match &shown.slots[at] {
                    Slot::Day(title) => day_header(c, title),
                    Slot::Item(index) => {
                        let lit = cursor.as_ref() == Some(&shown.keys[*index]);
                        let entry = &shown.items[*index];
                        let owner = merged
                            .then(|| crate::library::views::history_owner(window, &entry.url))
                            .flatten();
                        card(c, entry, profile.as_ref(), owner, tile, lit)
                    }
                }
            });
        return Body {
            element: scrolled_list(c, Section::History, rows, &handle),
            keys,
            columns: crate::library::panel::GRID_COLUMNS,
            open: Some(opener),
            rename: None,
            delete: None,
        };
    }
    let rows = virtual_list(list, &handle)
        .items_with(shown.revision, shown.slots.len(), virtual_items(&shown))
        .render(|at, _| match &shown.slots[at] {
            Slot::Day(title) => day_header(c, title),
            Slot::Item(index) => {
                let entry = &shown.items[*index];
                let lit = cursor.as_ref() == Some(&shown.keys[*index]);
                let owner = merged
                    .then(|| crate::library::views::history_owner(window, &entry.url))
                    .flatten();
                row(c, entry, profile.as_ref(), owner, lit)
            }
        });
    Body {
        element: scrolled_list(c, Section::History, rows, &handle),
        keys,
        columns: 1,
        open: Some(opener),
        rename: None,
        delete: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str, title: &str, at: i64) -> HistoryEntry {
        HistoryEntry {
            url: url.to_owned(),
            title: title.to_owned(),
            favicon: None,
            visits: 1,
            last_visit: at,
            visit_times: Vec::new(),
        }
    }

    #[test]
    fn history_narrows_as_you_type_and_widens_on_backspace() {
        let now = today(40 * 86_400_000) + 12 * 3_600_000;
        let history = Arc::new(History::from_entries(vec![
            entry("https://cats.example/a", "Cat pictures", now - 1_000),
            entry("https://dogs.example/b", "Dog pictures", now - 2_000),
            entry("https://cats.example/c", "Cat videos", now - 3_000),
        ]));
        let all = shown_entries("hist", Some(&history), "", now);
        assert_eq!(all.items.len(), 3);
        let cats = shown_entries("hist", Some(&history), "cat", now);
        assert_eq!(cats.items.len(), 2);
        let videos = shown_entries("hist", Some(&history), "cat vid", now);
        assert_eq!(videos.items.len(), 1);
        assert_eq!(videos.items[0].title, "Cat videos");
        let back = shown_entries("hist", Some(&history), "cat", now);
        assert_eq!(back.items.len(), 2);
        forget_window("hist");
    }

    #[test]
    fn the_same_history_and_query_reuse_the_last_layout() {
        let now = today(40 * 86_400_000) + 12 * 3_600_000;
        let history = Arc::new(History::from_entries(vec![entry(
            "https://a.example",
            "A",
            now,
        )]));
        let first = shown_entries("hist-memo", Some(&history), "", now);
        let again = shown_entries("hist-memo", Some(&history), "", now + 1);
        assert_eq!(first.revision, again.revision);
        let changed = Arc::new(History::from_entries(vec![entry(
            "https://b.example",
            "B",
            now,
        )]));
        let rebuilt = shown_entries("hist-memo", Some(&changed), "", now);
        assert_ne!(first.revision, rebuilt.revision);
        forget_window("hist-memo");
    }

    #[test]
    fn a_hundred_thousand_entries_search_quickly() {
        let now = today(400 * 86_400_000) + 12 * 3_600_000;
        let history = Arc::new(History::from_entries((0..100_000).map(|i| {
            entry(
                &format!("https://site{i}.example/page"),
                &format!("Page {i}"),
                now - i64::from(i) * 60_000,
            )
        })));
        let started = std::time::Instant::now();
        let all = shown_entries("hist-big", Some(&history), "", now);
        let one = shown_entries("hist-big", Some(&history), "site99999", now);
        assert_eq!(all.items.len(), 100_000);
        assert_eq!(one.items.len(), 1);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        forget_window("hist-big");
    }
}
