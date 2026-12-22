use crate::model::SidebarSide;
use crate::settings::{
    AddressBar, AddressBarAction, AddressBarButtons, Appearance, SelectedTabGlowSetting, Settings,
};

pub(crate) fn over(mut settings: Settings) -> Settings {
    if ardia_theme::dusk::enabled() {
        settings.sidebar_side = SidebarSide::Right;
        settings.address_bar = AddressBar::Sidebar;
        settings.address_bar_action = AddressBarAction::Bookmark;
        settings.address_bar_buttons = AddressBarButtons::Always;
        settings.sidebar_width = f64::from(ardia_theme::dusk::SIDEBAR_WIDTH);
        settings.appearance = Appearance::Dark;
        settings.element_outlines = false;
        settings.selected_tab_glow = SelectedTabGlowSetting::Off;
    }
    settings
}
