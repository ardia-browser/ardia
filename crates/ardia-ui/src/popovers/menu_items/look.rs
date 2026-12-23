use ardia_state::BrowserState;
use ardia_state::windows::{BrowserWindow, WindowKind};

use super::browser_layout_items;
use crate::msg::Msg;
use crate::popovers::context_menu::{MenuEntry, MenuItem};
use crate::primitives::icons::Icon;
use crate::settings::SettingsDestination;

pub fn look_section(state: &BrowserState, window: &BrowserWindow) -> Vec<MenuEntry> {
    let layout = MenuEntry::submenu(
        "browserLayout",
        "Browser Layout",
        Some(Icon::SidebarLeft),
        browser_layout_items(state, window),
    );
    let theme = (window.kind != WindowKind::Incognito).then(|| {
        MenuItem::new("editTheme", "Edit Theme…")
            .icon(Icon::Palette)
            .msg(Msg::SettingsTo(SettingsDestination::theme(
                window.profile_id.clone(),
            )))
            .entry()
    });
    [layout].into_iter().chain(theme).collect()
}
