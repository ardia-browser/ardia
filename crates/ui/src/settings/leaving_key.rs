use gpui::{Context, Window};

use super::SettingsWindowView;
use crate::msg::Msg;

impl SettingsWindowView {
    pub(super) fn close_menus_left_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active() || (self.menu.is_none() && !self.scale_menu) {
            return;
        }
        telemetry::counts::count("popover_closes_on_deactivate");
        self.handle(Msg::CloseOverlays, window, cx);
    }

    pub(super) fn return_menu_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.menu_return.take();
        if self.menu_focus.is_focused(window) {
            let back = previous
                .filter(|previous| previous.is_rendered(window))
                .unwrap_or_else(|| self.focus.clone());
            window.focus(&back, cx);
        }
    }
}
