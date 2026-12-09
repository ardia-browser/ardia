use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use ardia_state::TabId;
use ardia_state::tabs::url_host;
use gpui::{AnyElement, Bounds, IntoElement, Pixels, SharedString, Styled, canvas};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Full,
    Edit,
    InlineEdit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactAddress {
    pub tab: TabId,
    pub phase: Phase,
}

thread_local! {
    static ROW_BOUNDS: RefCell<HashMap<String, Bounds<Pixels>>> = RefCell::new(HashMap::new());
    static PAGE_PRESSED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

pub fn note_page_press(window: &str) {
    PAGE_PRESSED.with(|set| {
        set.borrow_mut().insert(window.to_owned());
    });
}

pub fn take_page_press(window: &str) -> bool {
    PAGE_PRESSED.with(|set| set.borrow_mut().remove(window))
}

pub fn after_page_press(current: Option<CompactAddress>) -> Option<CompactAddress> {
    current.filter(|state| state.phase == Phase::Edit)
}

pub fn after_press(_current: Option<&CompactAddress>, tab: &TabId) -> Option<CompactAddress> {
    Some(CompactAddress {
        tab: tab.clone(),
        phase: Phase::InlineEdit,
    })
}

pub fn reconcile(
    current: Option<CompactAddress>,
    active: Option<&TabId>,
    compact: bool,
) -> Option<CompactAddress> {
    current.filter(|state| compact && active == Some(&state.tab))
}

pub fn phase_of(current: Option<&CompactAddress>, tab: &TabId) -> Option<Phase> {
    current
        .filter(|state| &state.tab == tab)
        .map(|state| state.phase)
}

pub fn should_expand_top_app(armed: Option<&TabId>, active: Option<&TabId>, tab: &TabId) -> bool {
    armed == Some(tab) && active == Some(tab)
}

pub fn reconcile_top_app_click_arm(armed: Option<TabId>, active: Option<&TabId>) -> Option<TabId> {
    armed.filter(|tab| active == Some(tab))
}

pub fn top_app_expansion_hover_is_current(
    current: Option<&(TabId, bool, u64)>,
    tab: &TabId,
    epoch: u64,
) -> bool {
    current.is_some_and(|(current_tab, open, current_epoch)| {
        current_tab == tab && *open && *current_epoch == epoch
    })
}

pub fn shown_text(phase: Option<Phase>, url: &str, title: SharedString) -> Option<SharedString> {
    match phase {
        Some(Phase::Edit | Phase::Full) => Some(SharedString::from(url.to_owned())),
        Some(Phase::InlineEdit) => None,
        None => match url_host(url) {
            host if host.is_empty() => Some(title),
            host => Some(SharedString::from(host)),
        },
    }
}

pub fn record_row(window: &str, bounds: Bounds<Pixels>) {
    ROW_BOUNDS.with(|map| {
        map.borrow_mut().insert(window.to_owned(), bounds);
    });
}

pub fn row_bounds(window: &str) -> Option<Bounds<Pixels>> {
    ROW_BOUNDS.with(|map| map.borrow().get(window).copied())
}

pub fn row_probe(window: String) -> AnyElement {
    canvas(
        move |bounds, _, _| record_row(&window, bounds),
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str) -> TabId {
        TabId::from(id)
    }

    #[test]
    fn a_press_shows_the_full_url_without_opening_the_command_panel() {
        let full = after_press(None, &tab("a")).expect("press shows the full address");
        assert_eq!(full.phase, Phase::InlineEdit);
    }

    #[test]
    fn a_press_on_another_row_enters_editing_for_that_tab() {
        let edit = CompactAddress {
            tab: tab("a"),
            phase: Phase::Edit,
        };
        let other = after_press(Some(&edit), &tab("b")).expect("other row starts at full");
        assert_eq!(other.tab, tab("b"));
        assert_eq!(other.phase, Phase::InlineEdit);
    }

    #[test]
    fn switching_tabs_or_leaving_compact_returns_the_row_to_host() {
        let full = CompactAddress {
            tab: tab("a"),
            phase: Phase::Full,
        };
        assert_eq!(
            reconcile(Some(full.clone()), Some(&tab("a")), true),
            Some(full.clone())
        );
        assert_eq!(reconcile(Some(full.clone()), Some(&tab("b")), true), None);
        assert_eq!(reconcile(Some(full), Some(&tab("a")), false), None);
        assert_eq!(reconcile(None, Some(&tab("a")), true), None);
    }

    #[test]
    fn shown_text_is_the_host_then_the_full_url_then_nothing_while_editing() {
        let url = "https://www.example.com/docs/page";
        assert_eq!(
            shown_text(None, url, SharedString::from("Title")),
            Some(SharedString::from("example.com"))
        );
        assert_eq!(
            shown_text(None, "", SharedString::from("Title")),
            Some(SharedString::from("Title"))
        );
        assert_eq!(
            shown_text(Some(Phase::Full), url, SharedString::from("Title")),
            Some(SharedString::from(url))
        );
        assert_eq!(
            shown_text(Some(Phase::Edit), url, SharedString::from("Title")),
            Some(SharedString::from(url))
        );
    }

    #[test]
    fn phase_is_only_reported_for_the_tab_it_belongs_to() {
        let edit = CompactAddress {
            tab: tab("a"),
            phase: Phase::Full,
        };
        assert_eq!(phase_of(Some(&edit), &tab("a")), Some(Phase::Full));
        assert_eq!(phase_of(Some(&edit), &tab("b")), None);
        assert_eq!(phase_of(None, &tab("a")), None);
    }

    #[test]
    fn a_top_app_expands_only_on_a_following_press_after_it_is_active() {
        let id = tab("a");
        assert!(!should_expand_top_app(None, None, &id));
        assert!(!should_expand_top_app(Some(&id), None, &id));
        assert!(should_expand_top_app(Some(&id), Some(&id), &id));
        assert!(!should_expand_top_app(Some(&id), Some(&tab("b")), &id));
    }

    #[test]
    fn an_armed_top_app_survives_unrelated_events_while_it_stays_active() {
        let id = tab("a");
        assert_eq!(
            reconcile_top_app_click_arm(Some(id.clone()), Some(&id)),
            Some(id.clone())
        );
        assert_eq!(reconcile_top_app_click_arm(Some(id), Some(&tab("b"))), None);
    }

    #[test]
    fn expansion_rearm_ignores_stale_tile_leave_and_accepts_lane_leave() {
        let id = tab("a");
        assert!(top_app_expansion_hover_is_current(
            Some(&(id.clone(), true, 8)),
            &id,
            8
        ));
        assert!(!top_app_expansion_hover_is_current(
            Some(&(id.clone(), true, 9)),
            &id,
            8
        ));
        assert!(top_app_expansion_hover_is_current(
            Some(&(id.clone(), true, 9)),
            &id,
            9
        ));
        assert!(!top_app_expansion_hover_is_current(
            Some(&(id.clone(), false, 8)),
            &id,
            8
        ));
    }
}
