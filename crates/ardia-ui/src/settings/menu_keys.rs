use std::rc::Rc;

use ardia_state::shortcuts::{Key, Platform, Shortcut, ShortcutMap};
use gpui::{App, KeyBinding, KeyBindingContextPredicate};

use crate::keybindings::{RunCommand, SETTINGS_CONTEXT, keystrokes_on};

pub const MENU_COMMANDS: [&str; 6] = [
    "findInPage",
    "focusCommandBar",
    "searchTabs",
    "closeTab",
    "closeWindow",
    "std:closeWindow:",
];

pub fn types_a_character(shortcut: &Shortcut) -> bool {
    let modifiers = shortcut.modifiers;
    modifiers.option
        && !modifiers.command
        && !modifiers.control
        && !modifiers.function
        && matches!(shortcut.key, Key::Char(_) | Key::Space)
}

pub(crate) fn bindings_on(platform: Platform, map: &ShortcutMap, cx: &App) -> Vec<KeyBinding> {
    let Ok(settings) = KeyBindingContextPredicate::parse(SETTINGS_CONTEXT) else {
        return Vec::new();
    };
    let settings = Rc::new(settings);
    let mut out = Vec::new();
    for id in MENU_COMMANDS.into_iter().filter(|_| platform.is_mac()) {
        let typed = map.bindings(id).iter().filter(|key| types_a_character(key));
        for keys in typed.flat_map(|key| keystrokes_on(platform, key, map.layer())) {
            let run = Box::new(RunCommand::new(id));
            out.extend(KeyBinding::load(&keys, run, Some(settings.clone()), false, None, cx).ok());
        }
    }
    out
}
