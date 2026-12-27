use ardia_state::commands::Command;
use ardia_state::platform::PlatformProfile;
use ardia_state::{BrowserState, WindowId};

pub(super) fn offer(closed: &BrowserState, window: &WindowId, group: &str) -> Option<String> {
    let way = if PlatformProfile::current().capabilities.closed_groups_menu() {
        crate::menu_bridge::recently_closed_groups_in(closed, Some(window))
            .iter()
            .find(|(entry, _)| entry.as_str() == group)?;
        "History \u{203a} Recently Closed Groups"
    } else {
        closed
            .newest_closed(Some(window))
            .filter(|entry| entry.id() == group)?;
        Command::ReopenClosedTab.title(None)
    };
    Some(format!(" {way} brings it back."))
}
