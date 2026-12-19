use ardia_state::{BrowserState, TabId, WindowId};

pub fn swipe_context_changed(
    before: &BrowserState,
    after: &BrowserState,
    window: &WindowId,
    swiped: Option<&TabId>,
) -> bool {
    let swiped_gone = swiped.is_some_and(|tab| {
        after
            .tab(tab.as_str())
            .is_none_or(|tab| &tab.window_id != window)
    });
    let id = window.as_str();
    swiped_gone
        || before.active_tab(id).map(|tab| &tab.id) != after.active_tab(id).map(|tab| &tab.id)
        || before.window(id).map(|w| &w.profile_id) != after.window(id).map(|w| &w.profile_id)
}
