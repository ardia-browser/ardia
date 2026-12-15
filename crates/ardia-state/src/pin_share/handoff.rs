use std::sync::Arc;

use crate::ids::{TabId, WindowId};
use crate::state::BrowserState;
use crate::tabs::Tab;
use crate::windows::BrowserWindow;

use super::{family_of, holder_of_page, is_regular, shared_list_tab};

pub fn is_handoff_copy(s: &BrowserState, page: &Tab, copy: &Tab) -> bool {
    page.pin_key() == copy.pin_key()
        && page.container_id == copy.container_id
        && !page.is_incognito()
        && is_regular(s.windows.get(&page.window_id))
        && is_regular(s.windows.get(&copy.window_id))
        && family_of(s, page, copy)
        && if s.in_pinned_container(page.id.as_str()) {
            s.in_pinned_container(copy.id.as_str())
        } else {
            shared_list_tab(s, page) && shared_list_tab(s, copy)
        }
}

pub(crate) fn handoff_copy<'a>(
    s: &'a BrowserState,
    page: &Tab,
    source: &WindowId,
) -> Option<&'a Arc<Tab>> {
    let window = s.windows.get(source)?;
    window
        .tab_ids
        .iter()
        .filter_map(|id| s.tabs.get(id))
        .filter(|t| is_handoff_copy(s, page, t))
        .max_by_key(|t| {
            (
                holder_of_page(Some(t)) == Some(&page.id),
                window.active_tab() == Some(&t.id),
                t.profile_id == page.profile_id,
            )
        })
}

pub(super) fn swap_window(w: &mut BrowserWindow, a: &TabId, b: &TabId) {
    for id in w
        .tab_ids
        .iter_mut()
        .chain(w.active_tab_ids.values_mut())
        .chain(w.chrome.selection.iter_mut())
        .chain(w.chrome.selection_anchor.iter_mut())
    {
        if id == a {
            *id = b.clone();
        } else if id == b {
            *id = a.clone();
        }
    }
}
