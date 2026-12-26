use ardia_state::commands::Command;
use ardia_state::shortcuts::Modifiers;
use gpui::{Context, Window};

use super::browser_window::BrowserWindowView;

impl BrowserWindowView {
    pub(super) fn run_shortcut(
        &mut self,
        id: &str,
        modifiers: Option<Modifiers>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id != Command::ToggleSidebar.id() || !gpui::key_repeats() {
            self.run_command_with_modifiers(id, modifiers, window, cx);
        }
    }
}
