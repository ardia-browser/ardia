use ardia_state::BrowserState;
use ardia_state::platform::PlatformProfile;

use super::Warning;

const COMES_BACK: &str = " brings it back.";

pub(super) fn offer(state: &BrowserState) -> Option<String> {
    let way = if PlatformProfile::current().capabilities.closed_groups_menu() {
        "History \u{203a} Recently Closed Groups".to_owned()
    } else {
        ardia_ui::keybindings::hint(state, "reopenClosedTab")?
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
