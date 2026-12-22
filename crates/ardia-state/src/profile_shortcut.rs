use crate::commands::Command;
use crate::ids::ProfileId;
use crate::shortcuts::Key;
use crate::shortcuts::{Modifiers, PROFILE_SHORTCUTS, Platform, Shortcut, ShortcutSource};

pub(super) fn new_tab_source(
    platform: Platform,
    profile: &ProfileId,
    index: usize,
) -> ShortcutSource {
    let keys = if index < PROFILE_SHORTCUTS {
        let digit = char::from_digit((index + 1) as u32, 10).unwrap_or('1');
        let modifiers = if platform.is_mac() {
            Modifiers {
                option: true,
                command: true,
                ..Modifiers::NONE
            }
        } else {
            Modifiers {
                control: true,
                option: true,
                ..Modifiers::NONE
            }
        };
        vec![Shortcut::new(Key::Char(digit), modifiers)]
    } else {
        Vec::new()
    };
    ShortcutSource {
        id: format!("{}:{profile}", Command::NewTabInProfile.id()),
        keys,
        fixed: false,
    }
}
