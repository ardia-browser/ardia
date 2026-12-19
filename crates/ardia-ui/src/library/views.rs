use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use ardia_state::downloads::Download;
use ardia_state::history::{History, HistoryEntry};
use ardia_state::settings::{LibraryView, SettingsPatch, SidebarLibraryViews};
use ardia_state::{Action, BrowserState, ProfileId};
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};

use crate::library::glyph::{self, Shown};
use crate::library::model::{LibraryMsg, LibraryUi, Section};
use crate::msg::Msg;
use crate::primitives::a11y::Accessible;
use crate::primitives::controls::{TabControl, tooltip};
use crate::primitives::pop_up_menu::{PopUpChoice, show_choices};
use crate::scale::px;
use crate::window::chrome::Chrome;

pub const BUTTON_INSET: f32 = 4.0;
pub const BUTTON_GLYPH: f32 = 13.0;
pub const LIST_GLYPH_LIFT: f32 = 0.5;
pub const GRID_GLYPH_LIFT: f32 = 0.5;
pub const ALL_PROFILES: &str = "All Profiles";

pub fn button_box() -> f32 {
    crate::library::panel::search_height() - 2.0 * BUTTON_INSET
}

pub fn button_radius() -> f32 {
    (crate::library::search::radius() - BUTTON_INSET).max(0.0)
}

pub fn view_of(views: &SidebarLibraryViews, section: Section) -> LibraryView {
    match section {
        Section::Media => views.media,
        Section::Downloads => views.downloads,
        Section::History => views.history,
        Section::Profiles => LibraryView::List,
    }
}

pub fn shown_view(state: &BrowserState, section: Section) -> LibraryView {
    view_of(&state.settings.sidebar_library_views, section)
}

pub fn toggled(views: &SidebarLibraryViews, section: Section) -> SidebarLibraryViews {
    let next = match view_of(views, section) {
        LibraryView::List => LibraryView::Cards,
        LibraryView::Cards => LibraryView::List,
    };
    let mut views = *views;
    match section {
        Section::Media => views.media = next,
        Section::Downloads => views.downloads = next,
        Section::History => views.history = next,
        Section::Profiles => {}
    }
    views
}

pub fn toggle_title(view: LibraryView) -> &'static str {
    match view {
        LibraryView::List => "Show as Cards",
        LibraryView::Cards => "Show as List",
    }
}

fn plate(
    id: &'static str,
    label: SharedString,
    tip: SharedString,
    c: &Chrome,
    child: AnyElement,
) -> gpui::Stateful<gpui::Div> {
    let p = *c.p;
    div()
        .id(id)
        .debug_selector(move || id.into())
        .a11y_button(label)
        .flex_none()
        .size(px(button_box()))
        .rounded(px(button_radius()))
        .flex()
        .items_center()
        .justify_center()
        .cursor_default()
        .map(|this| TabControl::hover_wash(this, p.tab_hover))
        .map(|this| TabControl::press_wash(this, p.tab_pressed))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .tooltip(tooltip(tip, c.p))
        .child(child)
}

pub fn view_toggle(c: &Chrome, section: Section) -> AnyElement {
    let views = c.state.settings.sidebar_library_views;
    let view = view_of(&views, section);
    let next = toggled(&views, section);
    let (mark, lift) = match view {
        LibraryView::List => (glyph::GRID, GRID_GLYPH_LIFT),
        LibraryView::Cards => (glyph::LIST, LIST_GLYPH_LIFT),
    };
    let title = toggle_title(view);
    plate(
        "library-view-toggle",
        SharedString::new_static(title),
        SharedString::new_static(title),
        c,
        div()
            .relative()
            .top(px(-lift))
            .child(glyph::glyph(
                button_box(),
                Shown::new(mark, BUTTON_GLYPH, c.p.icon),
            ))
            .into_any_element(),
    )
    .on_click(c.emit.click(Msg::Store(Action::UpdateSettings {
        patch: SettingsPatch::new().set("sidebarLibraryViews", next),
        from_sync: false,
    })))
    .into_any_element()
}

pub fn listed_profiles(state: &BrowserState) -> impl Iterator<Item = &ProfileId> {
    state
        .profile_order
        .iter()
        .filter(|id| !id.is_incognito() && state.profile(id.as_str()).is_some())
}

pub fn merges_profiles(state: &BrowserState, window: &str) -> bool {
    !crate::library::private(state, window)
        && state.window(window).is_some()
        && state.settings.sidebar_library_all_profiles
        && listed_profiles(state).nth(1).is_some()
}

pub fn profile_filter_of(
    state: &BrowserState,
    window: &str,
    chosen: Option<&ProfileId>,
) -> Option<ProfileId> {
    let chosen = chosen?;
    (merges_profiles(state, window) && listed_profiles(state).any(|id| id == chosen))
        .then(|| chosen.clone())
}

pub fn profile_name(state: &BrowserState, id: &ProfileId) -> Option<String> {
    state
        .profile(id.as_str())
        .map(|profile| profile.name.clone())
}

pub fn filter_title(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("Filter by Profile ({name})"),
        None => "Filter by Profile".to_owned(),
    }
}

pub fn profile_filter(c: &Chrome, ui: &LibraryUi) -> Option<AnyElement> {
    let window = c.window.id.as_str();
    if !merges_profiles(c.state, window) {
        return None;
    }
    let chosen = profile_filter_of(c.state, window, ui.profile.as_ref());
    let name = chosen.as_ref().and_then(|id| profile_name(c.state, id));
    let title = SharedString::from(filter_title(name.as_deref()));
    let mut choices = vec![PopUpChoice::new(
        ALL_PROFILES,
        chosen.is_none(),
        vec![Msg::Library(LibraryMsg::Profile(None))],
    )];
    for (index, id) in listed_profiles(c.state).enumerate() {
        let title = profile_name(c.state, id).unwrap_or_default();
        choices.push(
            PopUpChoice::new(
                title,
                chosen.as_ref() == Some(id),
                vec![Msg::Library(LibraryMsg::Profile(Some(id.clone())))],
            )
            .separated(index == 0),
        );
    }
    let host = Arc::clone(c.host);
    let emit = c.emit.clone();
    let tint = if chosen.is_some() {
        c.p.accent
    } else {
        c.p.icon
    };
    Some(
        plate(
            "library-profile-filter",
            title.clone(),
            title,
            c,
            glyph::glyph(button_box(), Shown::new(glyph::FILTER, BUTTON_GLYPH, tint)),
        )
        .on_click(move |_, window, cx| {
            show_choices(&host, &emit, &choices, window, cx);
        })
        .into_any_element(),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scope {
    pub merged: bool,
    pub filter: Option<ProfileId>,
}

pub fn scope_of(state: &BrowserState, window: &str, ui: &LibraryUi) -> Scope {
    Scope {
        merged: merges_profiles(state, window),
        filter: profile_filter_of(state, window, ui.profile.as_ref()),
    }
}

pub fn owned_by(download: &Download, state: &BrowserState, filter: Option<&ProfileId>) -> bool {
    if download.is_private() {
        return false;
    }
    let belongs = |id: &ProfileId| ardia_state::downloads::download_belongs_to(state, download, id);
    match filter {
        Some(filter) => belongs(filter),
        None => listed_profiles(state).any(belongs),
    }
}

struct DownloadMemo {
    list: Arc<ardia_state::downloads::DownloadList>,
    scope: Scope,
    own: Rc<[Download]>,
    shown: Rc<[Download]>,
}

thread_local! {
    static DOWNLOADS: RefCell<HashMap<String, DownloadMemo>> = RefCell::new(HashMap::new());
    static HISTORIES: RefCell<HashMap<String, HistoryMemo>> = RefCell::new(HashMap::new());
}

pub fn scoped_downloads(c: &Chrome, ui: &LibraryUi) -> Rc<[Download]> {
    let window = c.window.id.as_str();
    let own = crate::pages::downloads::shown_downloads(c.state, &c.window.id).items;
    let scope = scope_of(c.state, window, ui);
    if !scope.merged {
        return own;
    }
    DOWNLOADS.with(|cell| {
        let mut memos = cell.borrow_mut();
        if let Some(memo) = memos.get(window)
            && Arc::ptr_eq(&memo.list, &c.state.downloads)
            && memo.scope == scope
            && Rc::ptr_eq(&memo.own, &own)
        {
            return Rc::clone(&memo.shown);
        }
        let shown: Rc<[Download]> = c
            .state
            .downloads
            .items()
            .iter()
            .filter(|download| owned_by(download, c.state, scope.filter.as_ref()))
            .cloned()
            .collect();
        memos.insert(
            window.to_owned(),
            DownloadMemo {
                list: Arc::clone(&c.state.downloads),
                scope,
                own,
                shown: Rc::clone(&shown),
            },
        );
        shown
    })
}

struct HistoryMemo {
    sources: Vec<Arc<History>>,
    merged: Arc<History>,
    owners: HashMap<String, Option<ProfileId>>,
}

pub fn history_owners(sources: &[(ProfileId, Arc<History>)]) -> HashMap<String, Option<ProfileId>> {
    let mut owners: HashMap<String, Option<ProfileId>> = HashMap::new();
    for (id, history) in sources {
        for entry in history.entries() {
            match owners.get_mut(entry.url.as_str()) {
                Some(kept) if kept.as_ref() != Some(id) => *kept = None,
                Some(_) => {}
                None => {
                    owners.insert(entry.url.clone(), Some(id.clone()));
                }
            }
        }
    }
    owners
}

pub fn history_owner(window: &str, url: &str) -> Option<ProfileId> {
    HISTORIES.with(|cell| {
        cell.borrow()
            .get(window)
            .and_then(|memo| memo.owners.get(url).cloned().flatten())
    })
}

pub fn shows_owners(c: &Chrome) -> bool {
    let scope = scope_of(c.state, c.window.id.as_str(), &c.ui.library);
    scope.merged && scope.filter.is_none()
}

pub fn download_owner(state: &BrowserState, download: &Download) -> Option<ProfileId> {
    if download.is_private() {
        return None;
    }
    listed_profiles(state)
        .find(|id| ardia_state::downloads::download_belongs_to(state, download, id))
        .cloned()
}

pub fn shown_download_owner(c: &Chrome, download: &Download) -> Option<ProfileId> {
    shows_owners(c)
        .then(|| download_owner(c.state, download))
        .flatten()
}

pub fn owned_label(state: &BrowserState, label: String, owner: Option<&ProfileId>) -> String {
    match owner.and_then(|id| state.profile(id.as_str())) {
        Some(profile) => format!("{label}, {}", profile.name),
        None => label,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgePlace {
    Row,
    Card,
}

pub const BADGE_ROW: f32 = 11.0;
pub const BADGE_CARD: f32 = 14.0;
pub const BADGE_RING: f32 = 1.5;
pub const BADGE_OVERHANG: f32 = 4.0;
pub const BADGE_CARD_INSET: f32 = 6.0;

pub fn profile_badge(c: &Chrome, owner: &ProfileId, place: BadgePlace) -> Option<AnyElement> {
    let profile = c.state.profile(owner.as_str())?;
    let size = match place {
        BadgePlace::Row => BADGE_ROW,
        BadgePlace::Card => BADGE_CARD,
    };
    let outer = size + 2.0 * BADGE_RING;
    Some(
        div()
            .debug_selector(move || match place {
                BadgePlace::Row => "library-owner-badge-row".into(),
                BadgePlace::Card => "library-owner-badge-card".into(),
            })
            .absolute()
            .map(|this| match place {
                BadgePlace::Row => this.right(px(-BADGE_OVERHANG)).bottom(px(-BADGE_OVERHANG)),
                BadgePlace::Card => this.left(px(BADGE_CARD_INSET)).top(px(BADGE_CARD_INSET)),
            })
            .size(px(outer))
            .rounded_full()
            .p(px(BADGE_RING))
            .bg(c.p.group_fill)
            .child(crate::profiles::profile_badge(
                c.host.as_ref(),
                profile,
                size,
            ))
            .into_any_element(),
    )
}

pub fn merged_history(sources: &[Arc<History>]) -> History {
    let mut by_url: HashMap<&str, HistoryEntry> = HashMap::new();
    for history in sources {
        for entry in history.entries() {
            match by_url.get_mut(entry.url.as_str()) {
                Some(kept) if kept.last_visit >= entry.last_visit => {
                    kept.visits += entry.visits;
                }
                Some(kept) => {
                    let visits = kept.visits + entry.visits;
                    *kept = entry.clone();
                    kept.visits = visits;
                }
                None => {
                    by_url.insert(entry.url.as_str(), entry.clone());
                }
            }
        }
    }
    let mut entries: Vec<HistoryEntry> = by_url.into_values().collect();
    entries.sort_by(|a, b| b.last_visit.cmp(&a.last_visit).then(a.url.cmp(&b.url)));
    History::from_entries(entries)
}

pub fn scoped_history(c: &Chrome, ui: &LibraryUi, own: Option<ProfileId>) -> Option<Arc<History>> {
    let window = c.window.id.as_str();
    let scope = scope_of(c.state, window, ui);
    if let Some(filter) = scope.filter.as_ref() {
        return c.state.history_of(filter).cloned();
    }
    if !scope.merged {
        return own.and_then(|own| c.state.history_of(&own).cloned());
    }
    let mut owned: Vec<(ProfileId, Arc<History>)> = Vec::new();
    for id in listed_profiles(c.state) {
        if let Some(history) = c.state.history_of(id)
            && !owned.iter().any(|(_, kept)| Arc::ptr_eq(kept, history))
        {
            owned.push((id.clone(), Arc::clone(history)));
        }
    }
    let sources: Vec<Arc<History>> = owned
        .iter()
        .map(|(_, history)| Arc::clone(history))
        .collect();
    HISTORIES.with(|cell| {
        let mut memos = cell.borrow_mut();
        if let Some(memo) = memos.get(window)
            && memo.sources.len() == sources.len()
            && memo
                .sources
                .iter()
                .zip(&sources)
                .all(|(a, b)| Arc::ptr_eq(a, b))
        {
            return Some(Arc::clone(&memo.merged));
        }
        let merged = match sources.as_slice() {
            [] => return None,
            [only] => Arc::clone(only),
            _ => Arc::new(merged_history(&sources)),
        };
        memos.insert(
            window.to_owned(),
            HistoryMemo {
                sources,
                merged: Arc::clone(&merged),
                owners: history_owners(&owned),
            },
        );
        Some(merged)
    })
}

pub fn forget_window(window: &str) {
    DOWNLOADS.with(|cell| cell.borrow_mut().remove(window));
    HISTORIES.with(|cell| cell.borrow_mut().remove(window));
    crate::library::profile_edit::forget_window(window);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_starts_as_cards_and_the_rest_as_lists() {
        let views = SidebarLibraryViews::default();
        assert_eq!(view_of(&views, Section::Media), LibraryView::Cards);
        assert_eq!(view_of(&views, Section::Downloads), LibraryView::List);
        assert_eq!(view_of(&views, Section::History), LibraryView::List);
        assert_eq!(view_of(&views, Section::Profiles), LibraryView::List);
    }

    #[test]
    fn the_toggle_flips_only_its_own_section() {
        let views = SidebarLibraryViews::default();
        let flipped = toggled(&views, Section::Downloads);
        assert_eq!(flipped.downloads, LibraryView::Cards);
        assert_eq!(flipped.media, views.media);
        assert_eq!(flipped.history, views.history);
        assert_eq!(toggled(&flipped, Section::Downloads), views);
        assert_eq!(toggled(&views, Section::Profiles), views);
        assert_eq!(toggle_title(LibraryView::List), "Show as Cards");
        assert_eq!(toggle_title(LibraryView::Cards), "Show as List");
    }

    #[test]
    fn the_filter_names_its_profile() {
        assert_eq!(filter_title(None), "Filter by Profile");
        assert_eq!(filter_title(Some("Work")), "Filter by Profile (Work)");
    }

    #[test]
    fn merging_keeps_one_entry_per_page_newest_first() {
        let entry = |url: &str, at: i64| HistoryEntry {
            url: url.to_owned(),
            title: url.to_owned(),
            favicon: None,
            visits: 1,
            last_visit: at,
            visit_times: Vec::new(),
        };
        let a = Arc::new(History::from_entries(vec![
            entry("https://a", 10),
            entry("https://b", 5),
        ]));
        let b = Arc::new(History::from_entries(vec![
            entry("https://a", 20),
            entry("https://c", 1),
        ]));
        let merged = merged_history(&[a, b]);
        let urls: Vec<(&str, i64, u32)> = merged
            .entries()
            .map(|e| (e.url.as_str(), e.last_visit, e.visits))
            .collect();
        assert_eq!(
            urls,
            [
                ("https://a", 20, 2),
                ("https://b", 5, 1),
                ("https://c", 1, 1)
            ]
        );
    }

    #[test]
    fn a_page_only_one_profile_visited_carries_that_profiles_badge() {
        let entry = |url: &str| HistoryEntry {
            url: url.to_owned(),
            title: url.to_owned(),
            favicon: None,
            visits: 1,
            last_visit: 1,
            visit_times: Vec::new(),
        };
        let home = ProfileId::new("home");
        let work = ProfileId::new("work");
        let owners = history_owners(&[
            (
                home.clone(),
                Arc::new(History::from_entries(vec![
                    entry("https://a"),
                    entry("https://b"),
                ])),
            ),
            (
                work.clone(),
                Arc::new(History::from_entries(vec![
                    entry("https://a"),
                    entry("https://c"),
                ])),
            ),
        ]);
        assert_eq!(owners["https://a"], None);
        assert_eq!(owners["https://b"], Some(home));
        assert_eq!(owners["https://c"], Some(work));
        assert_eq!(BADGE_ROW + 2.0 * BADGE_RING, 14.0);
    }

    #[test]
    fn a_filtered_scope_keeps_only_that_profiles_downloads() {
        let mut state = BrowserState::default();
        let work = ProfileId::new("work");
        state.profile_order = Arc::new(vec![ProfileId::new("default"), work.clone()]);
        let mut mine = crate::library::items::sample_download("a");
        mine.profile = Some("work".into());
        let mut other = crate::library::items::sample_download("b");
        other.profile = Some(String::new());
        let mut private = crate::library::items::sample_download("c");
        private.off_the_record = Some(true);
        assert!(owned_by(&mine, &state, Some(&work)));
        assert!(!owned_by(&other, &state, Some(&work)));
        assert!(!owned_by(&private, &state, None));
    }

    #[test]
    fn merged_downloads_match_the_engine_profile_folder_not_the_profile_id() {
        let mut state = BrowserState::default();
        let home = ProfileId::new("default");
        let work = ProfileId::new("p-work");
        for (id, name) in [(&home, "Personal"), (&work, "Work")] {
            Arc::make_mut(&mut state.profiles).insert(
                id.clone(),
                Arc::new(ardia_state::profiles::Profile::new(
                    id.clone(),
                    name,
                    ardia_theme::ProfileColor::Blue,
                    0,
                )),
            );
        }
        state.profile_order = Arc::new(vec![home.clone(), work.clone()]);
        let mut saved = crate::library::items::sample_download("a");
        saved.profile = Some(String::new());
        let mut worked = crate::library::items::sample_download("b");
        worked.profile = Some("Profile p-work".into());
        let mut stray = crate::library::items::sample_download("c");
        stray.profile = Some("gone".into());
        assert!(owned_by(&saved, &state, None));
        assert!(owned_by(&saved, &state, Some(&home)));
        assert!(!owned_by(&saved, &state, Some(&work)));
        assert!(owned_by(&worked, &state, None));
        assert!(owned_by(&worked, &state, Some(&work)));
        assert!(!owned_by(&stray, &state, None));
    }
}
