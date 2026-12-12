use std::rc::Rc;
use std::sync::Arc;

use ardia_state::reading_list::{ReadingList, ReadingListItem, is_web_url};
use ardia_state::windows::WindowKind;
use ardia_state::{Action, BrowserState, ProfileId, TabId, WindowId};
use ardia_theme::layout::panel;
use gpui::{
    AnyElement, App, ClickEvent, ElementId, Entity, FontWeight, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::*,
};

use super::history_model::{host_label, matches_query};
use super::links::{OpenMode, open_mode_for, open_url};
use super::shell::{PAGE_WIDTH, empty_state, page_frame_with, page_header};
use crate::host::UiHost;
use crate::look::Palette;
use crate::primitives::a11y::{Accessible as _, Role};
use crate::primitives::controls::{ButtonKind, IconButton, PushButton};
use crate::primitives::favicon::{Favicon, favicon_of, render_favicon, resolve_favicon};
use crate::primitives::icons::Icon;
use crate::primitives::text_input::{InputEvent, InputStyle, TextInput};
use crate::primitives::virtual_list::{self, VirtualItem, virtual_list};
use crate::scale::px;
use crate::window::chrome::Chrome;

const SECTION_HEIGHT: f32 = 34.0;
const ROW_HEIGHT: f32 = 44.0;
const ROW_INSET_X: f32 = 16.0;
const ROW_PAD_X: f32 = 12.0;
const ROW_GAP: f32 = 10.0;
const HOST_MAX_WIDTH: f32 = 220.0;
const LIST_END_PAD: f32 = 40.0;

crate::window::forget::window_state! {
    static SEARCH_FOCUS_REQUESTS: Vec<WindowId>;
}

pub fn request_search_focus(window: &WindowId) {
    SEARCH_FOCUS_REQUESTS.with(|requests| {
        let mut requests = requests.borrow_mut();
        if !requests.contains(window) {
            requests.push(window.clone());
        }
    });
}

fn take_search_focus_request(window: &WindowId) -> bool {
    SEARCH_FOCUS_REQUESTS.with(|requests| {
        let mut requests = requests.borrow_mut();
        let before = requests.len();
        requests.retain(|waiting| waiting != window);
        requests.len() != before
    })
}

pub fn toggle_actions(
    state: &BrowserState,
    window: WindowId,
    tab: &ardia_state::tabs::Tab,
    now: i64,
) -> Vec<Action> {
    if tab.profile_id.is_incognito() || !is_web_url(&tab.url) {
        return Vec::new();
    }
    let saved = state
        .reading_list_of(&tab.profile_id)
        .is_some_and(|list| list.contains(&tab.url));
    if saved {
        vec![
            Action::RemoveReadingListItem {
                profile: tab.profile_id.clone(),
                url: tab.url.clone(),
            },
            Action::PushToast {
                window,
                toast: crate::popovers::toast::toast(
                    "Removed from Reading List",
                    ardia_state::windows::ToastKind::Info,
                    None,
                    now,
                ),
            },
        ]
    } else {
        vec![
            Action::SaveReadingListItem {
                profile: tab.profile_id.clone(),
                url: tab.url.clone(),
                title: tab.display_title(),
                added_at: None,
                read_at: None,
            },
            Action::PushToast {
                window,
                toast: crate::popovers::toast::copied("Added to Reading List", now),
            },
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Unread,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListRow {
    Header(&'static str),
    Item {
        item: ReadingListItem,
        first: bool,
        last: bool,
    },
}

pub fn build_rows(items: &[ReadingListItem], query: &str, filter: Filter) -> Vec<ListRow> {
    let trimmed = query.trim();
    let matched: Vec<ReadingListItem> = items
        .iter()
        .filter(|item| filter == Filter::All || item.read_at.is_none())
        .filter(|item| trimmed.is_empty() || matches_query(trimmed, &[&item.title, &item.url]))
        .cloned()
        .collect();
    if matched.is_empty() {
        return Vec::new();
    }
    let mut rows = Vec::with_capacity(matched.len() + 2);
    if !trimmed.is_empty() || filter == Filter::Unread {
        let count = matched.len();
        for (ix, item) in matched.into_iter().enumerate() {
            rows.push(ListRow::Item {
                item,
                first: ix == 0,
                last: ix + 1 == count,
            });
        }
        return rows;
    }
    let unread: Vec<ReadingListItem> = matched
        .iter()
        .filter(|item| item.read_at.is_none())
        .cloned()
        .collect();
    let read: Vec<ReadingListItem> = matched
        .into_iter()
        .filter(|item| item.read_at.is_some())
        .collect();
    if !unread.is_empty() {
        rows.push(ListRow::Header("Unread"));
        let count = unread.len();
        for (ix, item) in unread.into_iter().enumerate() {
            rows.push(ListRow::Item {
                item,
                first: ix == 0,
                last: ix + 1 == count,
            });
        }
    }
    if !read.is_empty() {
        rows.push(ListRow::Header("Read"));
        let count = read.len();
        for (ix, item) in read.into_iter().enumerate() {
            rows.push(ListRow::Item {
                item,
                first: ix == 0,
                last: ix + 1 == count,
            });
        }
    }
    rows
}

struct CachedRows {
    list: Option<Arc<ReadingList>>,
    query: String,
    filter: Filter,
    revision: u64,
    rows: Rc<[ListRow]>,
    items: Rc<[VirtualItem]>,
}

struct ReadingListUi {
    search: Entity<TextInput>,
    query_seen: String,
    filter: Filter,
    cached: Option<CachedRows>,
}

impl ReadingListUi {
    fn rows_for(
        &mut self,
        list: &Option<Arc<ReadingList>>,
        query: &str,
        filter: Filter,
    ) -> &CachedRows {
        let same_list = match (self.cached.as_ref().and_then(|c| c.list.as_ref()), list) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        let fresh = self
            .cached
            .as_ref()
            .is_some_and(|c| same_list && c.query == query && c.filter == filter);
        if !fresh {
            let sorted = list.as_ref().map(|l| l.sorted()).unwrap_or_default();
            let built = build_rows(&sorted, query, filter);
            let items: Rc<[VirtualItem]> = built
                .iter()
                .map(|row| match row {
                    ListRow::Header(title) => {
                        VirtualItem::new(SharedString::from(format!("h:{title}")), SECTION_HEIGHT)
                    }
                    ListRow::Item { item, .. } => {
                        VirtualItem::new(SharedString::from(format!("i:{}", item.url)), ROW_HEIGHT)
                    }
                })
                .collect();
            self.cached = Some(CachedRows {
                list: list.clone(),
                query: query.to_owned(),
                filter,
                revision: virtual_list::next_revision(),
                rows: built.into(),
                items,
            });
        }
        self.cached.as_ref().expect("cached reading list rows")
    }
}

fn list_key(window: &WindowId, tab: &TabId) -> SharedString {
    SharedString::from(format!("reading-list-page:{window}:{tab}"))
}

#[derive(Clone)]
struct Ctx {
    tab: TabId,
    window: WindowId,
    profile: ProfileId,
    incognito: bool,
    host: Arc<dyn UiHost>,
    p: Palette,
}

impl Ctx {
    fn open(&self, url: &str, mode: OpenMode) {
        if !self.incognito {
            self.host.dispatch(Action::SetReadingListRead {
                profile: self.profile.clone(),
                url: url.to_owned(),
                read_at: Some(ardia_state::store::now_ms()),
            });
        }
        open_url(&self.host, &self.window, &self.tab, url, mode);
    }

    fn toggle_read(&self, item: &ReadingListItem) {
        let next = if item.read_at.is_none() {
            Some(ardia_state::store::now_ms())
        } else {
            None
        };
        self.host.dispatch(Action::SetReadingListRead {
            profile: self.profile.clone(),
            url: item.url.clone(),
            read_at: next,
        });
    }

    fn remove(&self, url: &str) {
        self.host.dispatch(Action::RemoveReadingListItem {
            profile: self.profile.clone(),
            url: url.to_owned(),
        });
    }
}

#[derive(IntoElement)]
pub struct ReadingListPage {
    tab: TabId,
    window: WindowId,
    profile: ProfileId,
    incognito: bool,
    query: String,
    list: Option<Arc<ReadingList>>,
    host: Arc<dyn UiHost>,
    p: Palette,
}

impl ReadingListPage {
    pub fn new(c: &Chrome, tab: &ardia_state::tabs::Tab, query: &str) -> Self {
        let incognito = tab.profile_id.is_incognito()
            || c.state
                .window(tab.window_id.as_str())
                .is_some_and(|w| w.kind == WindowKind::Incognito);
        let owner = if tab.profile_id.is_incognito() {
            tab.profile_id.incognito_original()
        } else {
            tab.profile_id.clone()
        };
        ReadingListPage {
            tab: tab.id.clone(),
            window: tab.window_id.clone(),
            profile: owner.clone(),
            incognito,
            query: query.to_owned(),
            list: c.state.reading_list_of(&owner).cloned(),
            host: Arc::clone(c.host),
            p: *c.p,
        }
    }
}

impl RenderOnce for ReadingListPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = self.p;
        let key = list_key(&self.window, &self.tab);
        let forget_key = key.clone();
        let initial_query = self.query.clone();
        let style = InputStyle {
            text: p.text,
            placeholder: p.placeholder,
            caret: p.caret,
            selection: p.selection,
            font_size: crate::primitives::tokens::type_size::body(),
            weight: FontWeight::NORMAL,
        };
        let ui = window.use_keyed_state(
            ElementId::Name(SharedString::from(format!("reading-list-ui:{}", self.tab))),
            cx,
            move |_, cx| {
                virtual_list::forget(&forget_key);
                let search = cx.new(|cx| {
                    let mut input = TextInput::new("Search Reading List", cx);
                    if !initial_query.is_empty() {
                        input.set_text(initial_query.clone(), false, cx);
                    }
                    input
                });
                cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Changed { .. }) {
                        cx.notify();
                    }
                })
                .detach();
                ReadingListUi {
                    search,
                    query_seen: initial_query,
                    filter: Filter::All,
                    cached: None,
                }
            },
        );
        let search = ui.read(cx).search.clone();
        search.update(cx, |input, cx| input.set_style(style, cx));
        if ui.read(cx).query_seen != self.query {
            let next_query = self.query.clone();
            ui.update(cx, |ui, _| ui.query_seen = next_query.clone());
            search.update(cx, |input, cx| {
                input.set_text(next_query, false, cx);
            });
        }
        if take_search_focus_request(&self.window) {
            search.update(cx, |input, cx| input.select_all_text(cx));
            crate::primitives::text_input::focus_input(&search, window, cx);
        }
        let query = search.read(cx).text().to_owned();
        let filter = ui.read(cx).filter;
        let (revision, rows, items) = ui.update(cx, |ui, _| {
            let cached = ui.rows_for(&self.list, &query, filter);
            (
                cached.revision,
                Rc::clone(&cached.rows),
                Rc::clone(&cached.items),
            )
        });
        let total = self.list.as_ref().map_or(0, |l| l.len());
        let toggle_ui = ui.clone();
        let filter_action = (total > 0).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    PushButton::new(
                        "reading-list-filter",
                        if filter == Filter::All {
                            "Unread Only"
                        } else {
                            "Show All"
                        },
                        &p,
                    )
                    .kind(if filter == Filter::Unread {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Plain
                    })
                    .on_click(move |_, _, cx| {
                        toggle_ui.update(cx, |ui, cx| {
                            ui.filter = if ui.filter == Filter::All {
                                Filter::Unread
                            } else {
                                Filter::All
                            };
                            cx.notify();
                        });
                    }),
                )
                .into_any_element()
        });
        let header = page_header(
            "Reading List",
            Some(search.into_any_element()),
            filter_action,
            &p,
        );
        let ctx = Ctx {
            tab: self.tab,
            window: self.window,
            profile: self.profile,
            incognito: self.incognito,
            host: self.host,
            p,
        };
        let body = if rows.is_empty() {
            let message = if total == 0 {
                "Reading List is Empty"
            } else if !query.trim().is_empty() {
                "No search results found"
            } else {
                "All Caught Up"
            };
            empty_state(Icon::Incognito, message, &p)
        } else {
            let handle = virtual_list::owned_scroll_handle(key.clone(), ctx.window.as_str());
            let list_rows = Rc::clone(&rows);
            let list_view = virtual_list(key, &handle)
                .items_with(revision, items.len(), |ix| items[ix].clone())
                .render(move |ix, _| match &list_rows[ix] {
                    ListRow::Header(title) => section_header(title, &p),
                    ListRow::Item { item, first, last } => {
                        reading_list_row(&ctx, ix, item, *first, *last)
                    }
                });
            div()
                .id("reading-list-rows")
                .debug_selector(|| "reading-list-rows".into())
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&handle)
                .child(
                    div()
                        .w_full()
                        .pt(px(4.))
                        .pb(px(LIST_END_PAD))
                        .flex()
                        .justify_center()
                        .child(div().w(px(PAGE_WIDTH)).max_w_full().child(list_view)),
                )
                .into_any_element()
        };
        page_frame_with("reading-list-page", header, body, None)
    }
}

fn section_header(title: &'static str, p: &Palette) -> AnyElement {
    div()
        .w_full()
        .h(px(SECTION_HEIGHT))
        .px(px(ROW_INSET_X + ROW_PAD_X))
        .pb(px(4.))
        .flex()
        .items_end()
        .text_size(px(crate::primitives::tokens::type_size::small()))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text_secondary)
        .child(title)
        .into_any_element()
}

fn reading_list_row(
    ctx: &Ctx,
    at: usize,
    item: &ReadingListItem,
    first: bool,
    last: bool,
) -> AnyElement {
    let p = ctx.p;
    let unread = item.read_at.is_none();
    let label = host_label(&item.url);
    let shown = match ctx.host.page_favicon(&ctx.profile, &item.url) {
        Some(image) => Favicon::Image(image),
        None => resolve_favicon(
            favicon_of(&item.url, None, None, &label),
            ctx.host.as_ref(),
            &ctx.profile,
        ),
    };
    let radius = panel::RADIUS;
    let open = ctx.clone();
    let open_url_of = item.url.clone();
    let toggle = ctx.clone();
    let toggle_item = item.clone();
    let copy_url = item.url.clone();
    let remove = ctx.clone();
    let remove_url = item.url.clone();
    let title = if item.title.is_empty() {
        item.url.clone()
    } else {
        item.title.clone()
    };
    div()
        .id(("reading-list-row-frame", at))
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(ROW_INSET_X))
        .child(
            div()
                .id(("reading-list-row", at))
                .size_full()
                .flex()
                .items_center()
                .px(px(ROW_PAD_X))
                .gap(px(ROW_GAP))
                .bg(p.group_box)
                .hover(move |s| s.bg(p.row_hover))
                .when(first, |this| this.rounded_t(px(radius)))
                .when(last, |this| this.rounded_b(px(radius)))
                .child(
                    div()
                        .id(("reading-list-link", at))
                        .a11y(Role::Link, title.clone())
                        .debug_selector(move || format!("reading-list-link-{at}"))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .cursor_pointer()
                        .on_click(move |event: &ClickEvent, _, _| {
                            let modifiers = event.modifiers();
                            let mode = open_mode_for(
                                crate::keybindings::primary_held(&modifiers),
                                modifiers.shift,
                                modifiers.alt,
                                false,
                            );
                            open.open(&open_url_of, mode);
                        })
                        .child(render_favicon(&shown, 16., &p))
                        .child(
                            div()
                                .min_w_0()
                                .flex_shrink(1.)
                                .truncate()
                                .text_size(px(crate::primitives::tokens::type_size::body()))
                                .font_weight(if unread {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if unread { p.text } else { p.text_secondary })
                                .child(title),
                        )
                        .child(
                            div()
                                .flex_none()
                                .max_w(px(HOST_MAX_WIDTH))
                                .truncate()
                                .text_size(px(crate::primitives::tokens::type_size::small()))
                                .text_color(p.text_tertiary)
                                .child(label),
                        ),
                )
                .when(!ctx.incognito, |this| {
                    this.child(
                        IconButton::new(
                            ("reading-list-read", at),
                            if unread { Icon::Check } else { Icon::Incognito },
                            &p,
                        )
                        .square(26., 6.)
                        .glyph(13.)
                        .tooltip(
                            if unread {
                                "Mark as Read"
                            } else {
                                "Mark as Unread"
                            },
                            &p,
                        )
                        .on_click(move |_, _, _| toggle.toggle_read(&toggle_item)),
                    )
                })
                .child(
                    IconButton::new(("reading-list-copy", at), Icon::Copy, &p)
                        .square(26., 6.)
                        .glyph(13.)
                        .tooltip("Copy Link", &p)
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                copy_url.clone(),
                            ));
                        }),
                )
                .when(!ctx.incognito, |this| {
                    this.child(
                        IconButton::new(("reading-list-remove", at), Icon::Trash, &p)
                            .square(26., 6.)
                            .glyph(13.)
                            .tooltip("Remove from Reading List", &p)
                            .on_click(move |_, _, _| remove.remove(&remove_url)),
                    )
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(url: &str, title: &str, added_at: i64, read_at: Option<i64>) -> ReadingListItem {
        ReadingListItem {
            url: url.into(),
            title: title.into(),
            added_at,
            read_at,
        }
    }

    #[test]
    fn groups_unread_and_read_sections_and_filters_by_query_and_unread() {
        let items = vec![
            item("https://a.example/rust", "Rust Book", 300, None),
            item("https://b.example/swift", "Swift Guide", 200, Some(250)),
            item("https://c.example/design", "Design Notes", 100, None),
        ];
        let all = build_rows(&items, "", Filter::All);
        assert_eq!(all.len(), 5);
        assert_eq!(all[0], ListRow::Header("Unread"));
        assert_eq!(all[3], ListRow::Header("Read"));

        let unread = build_rows(&items, "", Filter::Unread);
        assert_eq!(unread.len(), 2);
        assert!(matches!(
            unread[0],
            ListRow::Item {
                first: true,
                last: false,
                ..
            }
        ));
        assert!(matches!(
            unread[1],
            ListRow::Item {
                first: false,
                last: true,
                ..
            }
        ));

        let searched = build_rows(&items, "swift", Filter::All);
        assert_eq!(searched.len(), 1);
        assert!(matches!(
            &searched[0],
            ListRow::Item { item, first: true, last: true } if item.url == "https://b.example/swift"
        ));
    }

    #[test]
    fn forget_window_clears_pending_search_focus_request() {
        let window = WindowId::new("w-reading-list-test");
        request_search_focus(&window);
        assert_eq!(
            crate::window::forget::kept_named(
                window.as_str(),
                "pages::reading_list::SEARCH_FOCUS_REQUESTS"
            ),
            1
        );
        crate::window::forget::forget_registered(window.as_str());
        assert_eq!(
            crate::window::forget::kept_named(
                window.as_str(),
                "pages::reading_list::SEARCH_FOCUS_REQUESTS"
            ),
            0
        );
    }
}
