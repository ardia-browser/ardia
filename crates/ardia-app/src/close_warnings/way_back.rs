use ardia_state::platform::PlatformProfile;
use ardia_state::{BrowserState, WindowId};

use super::Warning;

const COMES_BACK: &str = " brings it back.";

pub(super) fn offer(closed: &BrowserState, window: &WindowId, group: &str) -> Option<String> {
    let way = if PlatformProfile::current().capabilities.closed_groups_menu() {
        crate::menu_bridge::recently_closed_groups_in(closed, Some(window))
            .iter()
            .find(|(entry, _)| entry.as_str() == group)?;
        "History \u{203a} Recently Closed Groups".to_owned()
    } else {
        closed
            .newest_closed(Some(window))
            .filter(|entry| entry.id() == group)?;
        ardia_ui::keybindings::hint(closed, "reopenClosedTab")?
    };
    Some(format!(" {way}{COMES_BACK}"))
}

pub(super) fn named(question: &Warning) -> Option<&str> {
    let (_, way) = question
        .message
        .strip_suffix(COMES_BACK)?
        .split_once(". ")?;
    Some(way)
}
