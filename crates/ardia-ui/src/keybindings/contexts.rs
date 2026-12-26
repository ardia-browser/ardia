use std::rc::Rc;

use ardia_state::commands::Command;
use ardia_state::platform::PlatformCapabilities;
use ardia_state::shortcuts::Platform;
use gpui::KeyBindingContextPredicate;

use super::{APP_CONTEXT, BROWSER_CONTEXT, LITTLE_CONTEXT, SETTINGS_CONTEXT};

pub(super) fn contexts_for(id: &str) -> &'static [&'static str] {
    match Command::parse_id(id) {
        Some((command, _)) if command.is_app_wide() => &[APP_CONTEXT],
        Some((command, _)) if command.allowed_in_little_ardia() => {
            &[BROWSER_CONTEXT, LITTLE_CONTEXT]
        }
        Some(_) => &[BROWSER_CONTEXT],
        None => &[],
    }
}

pub(super) fn contexts_on(platform: Platform, id: &str) -> &'static [&'static str] {
    let closes_settings = id == Command::CloseTab.id()
        && PlatformCapabilities::for_os(platform).shortcut_closes_settings();
    if closes_settings {
        &[BROWSER_CONTEXT, LITTLE_CONTEXT, SETTINGS_CONTEXT]
    } else {
        contexts_for(id)
    }
}

pub(super) fn predicates() -> Vec<(&'static str, Rc<KeyBindingContextPredicate>)> {
    [
        APP_CONTEXT,
        BROWSER_CONTEXT,
        LITTLE_CONTEXT,
        SETTINGS_CONTEXT,
    ]
    .into_iter()
    .filter_map(|name| {
        KeyBindingContextPredicate::parse(name)
            .ok()
            .map(|predicate| (name, Rc::new(predicate)))
    })
    .collect()
}
