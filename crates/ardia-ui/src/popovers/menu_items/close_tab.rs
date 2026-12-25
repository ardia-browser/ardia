use ardia_state::tabs::Tab;
use ardia_state::{Action, BrowserState};

use super::{Facts, hint_when, store};
use crate::popovers::context_menu::{MenuEntry, MenuItem};
use crate::primitives::icons::Icon;

pub(super) fn close_tab_item(state: &BrowserState, tab: &Tab, f: &Facts) -> MenuEntry {
    MenuItem::new("close", "Close Tab")
        .icon(Icon::XMark)
        .shortcut(hint_when(f.active, state, "closeTab"))
        .msg(store(Action::CloseTabs {
            tabs: vec![tab.id.clone()],
            last_closes_window: state.pointer_close_closes_window(std::slice::from_ref(&tab.id)),
        }))
        .entry()
}

pub(super) fn pinned_tab_closes(state: &BrowserState, tab: &Tab, f: &Facts) -> bool {
    !f.tile && !ardia_state::pin_share::open_pages(state, &tab.id).is_empty()
}
