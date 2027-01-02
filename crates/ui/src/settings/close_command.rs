use gpui::Window;

use super::SettingsWindowView;

impl SettingsWindowView {
    pub(super) fn close_by_command(&self, id: &str, window: &mut Window) {
        if id == "closeTab" && gpui::key_repeats() {
            return;
        }
        if !self.query.trim().is_empty() {
            telemetry::counts::count("settings_searches_closed");
        }
        window.remove_window();
    }
}
