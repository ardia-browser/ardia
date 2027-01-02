use std::rc::Rc;

use gpui::KeyBindingContextPredicate;
use state::commands::Command;
use state::platform::PlatformCapabilities;
use state::shortcuts::Platform;

use super::{APP_CONTEXT, BROWSER_CONTEXT, LITTLE_CONTEXT, SETTINGS_CONTEXT};
use crate::little_search::own_shortcut::KEY_CONTEXT as SEARCH_BAR_CONTEXT;

pub(super) fn contexts_for(id: &str) -> &'static [&'static str] {
    match Command::parse_id(id) {
        Some((Command::SearchWithLittleArdia, _)) => &[APP_CONTEXT, SEARCH_BAR_CONTEXT],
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
        SEARCH_BAR_CONTEXT,
    ]
    .into_iter()
    .filter_map(|name| {
        KeyBindingContextPredicate::parse(name)
            .ok()
            .map(|predicate| (name, Rc::new(predicate)))
    })
    .collect()
}
