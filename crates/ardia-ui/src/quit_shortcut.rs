use ardia_state::commands::Command;
use gpui::Window;

pub const SHORTCUT_PRESS: &str = "shortcut";
pub const HELD_SHORTCUT_PRESS: &str = "heldShortcut";

pub fn app_command_for(id: &str, window: &Window) -> Option<String> {
    (id == Command::Quit.id()).then(|| {
        let press = if window.last_key_down_held() == Some(true) {
            HELD_SHORTCUT_PRESS
        } else {
            SHORTCUT_PRESS
        };
        format!("quit:{press}")
    })
}
