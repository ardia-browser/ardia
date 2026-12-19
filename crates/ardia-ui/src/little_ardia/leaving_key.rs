use gpui::{Context, Window};

use super::LittleArdiaWindowView;

impl LittleArdiaWindowView {
    pub(super) fn window_left_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.removed || window.is_window_active() {
            return;
        }
        let history = self.history_menu.close_history();
        let menu = self.menu.take().is_some();
        if !history && !menu {
            return;
        }
        ardia_telemetry::counts::count("popover_closes_on_deactivate");
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }
}
