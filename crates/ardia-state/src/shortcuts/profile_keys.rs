use super::{Key, Modifiers, PROFILE_SHORTCUTS, Platform, Shortcut, ShortcutSource};
use crate::commands::Command;
use crate::ids::ProfileId;

pub(super) fn sources(
    platform: Platform,
    profiles: &[ProfileId],
    hidden: impl Fn(&ProfileId) -> bool,
) -> Vec<ShortcutSource> {
    let mut sources = Vec::with_capacity(profiles.len() * 2);
    let mut numbered = 0;
    for profile in profiles {
        let keys = if numbered < PROFILE_SHORTCUTS && !hidden(profile) {
            numbered += 1;
            let digit = char::from_digit(numbered as u32, 10).unwrap_or('1');
            let modifiers = if platform.is_mac() {
                Modifiers {
                    control: true,
                    ..Modifiers::NONE
                }
            } else {
                Modifiers {
                    option: true,
                    ..Modifiers::NONE
                }
            };
            vec![Shortcut::new(Key::Char(digit), modifiers)]
        } else {
            Vec::new()
        };
        sources.push(ShortcutSource {
            id: format!("{}:{profile}", Command::SwitchProfile.id()),
            keys,
            fixed: false,
        });
        sources.push(ShortcutSource {
            id: format!("{}:{profile}", Command::NewLittleArdia.id()),
            keys: Vec::new(),
            fixed: false,
        });
    }
    sources
}
