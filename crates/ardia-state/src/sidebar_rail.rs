use crate::model::TabLayout;
use crate::settings::CollapsedTabs;
use crate::state::BrowserState;

impl BrowserState {
    pub fn collapses_to_rail(&self, window: &str) -> bool {
        self.settings.collapsed_tabs == CollapsedTabs::Icons
            && self.tab_layout(window) == TabLayout::Sidebar
            && self
                .windows
                .get(window)
                .is_some_and(|w| w.kind.shows_sidebar())
    }

    pub fn sidebar_rail_shown(&self, window: &str) -> bool {
        self.collapses_to_rail(window) && self.auto_hides_tabs(window)
    }
}
