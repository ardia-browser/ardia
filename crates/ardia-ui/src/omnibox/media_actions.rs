use std::sync::Arc;

use ardia_state::BrowserState;
use ardia_state::commands::Command;
use ardia_state::omnibox::bar_keywords::keyword_strings;
use ardia_state::omnibox::suggest::{CommandAction, PreparedAction};

use super::spec_symbol;

pub(super) fn media_actions(state: &BrowserState, window: &str) -> Vec<CommandAction> {
    let mut rows = mute_actions(state, window);
    rows.extend(speed_actions(state, window));
    rows
}

pub(super) fn speed_rows_changed(
    actions: &[Arc<PreparedAction>],
    state: &BrowserState,
    window: Option<&str>,
) -> bool {
    let offered = window.is_some_and(|window| crate::media::speed::offers_commands(state, window));
    let shown = actions
        .iter()
        .any(|action| action.action().id.split(':').next() == Some(Command::PlaybackSpeed.id()));
    offered != shown
}

fn speed_actions(state: &BrowserState, window: &str) -> Vec<CommandAction> {
    if !crate::media::speed::offers_commands(state, window) {
        return Vec::new();
    }
    let spec = Command::PlaybackSpeed.spec();
    spec.variants
        .iter()
        .map(|variant| {
            let id = format!("{}:{}", Command::PlaybackSpeed.id(), variant.arg);
            CommandAction {
                title: spec.command_bar_title(Some(variant.arg)),
                hint: None,
                icon: spec_symbol(Command::PlaybackSpeed, Some(variant.arg)),
                keywords: keyword_strings(&id),
                id,
            }
        })
        .collect()
}

fn mute_actions(state: &BrowserState, window: &str) -> Vec<CommandAction> {
    let tab = state.shown_page(window);
    let Some(tab) = tab else {
        return Vec::new();
    };
    let mute = ardia_state::mute::mute_state(state, tab);
    let id = Command::ToggleMute.id();
    let site_id = format!("{id}:site");
    vec![
        CommandAction {
            id: id.to_owned(),
            title: ardia_state::mute::mute_title(mute).to_owned(),
            keywords: keyword_strings(id),
            hint: None,
            icon: spec_symbol(Command::ToggleMute, None),
        },
        CommandAction {
            title: ardia_state::mute::site_mute_title(mute).to_owned(),
            keywords: keyword_strings(&site_id),
            hint: None,
            icon: spec_symbol(Command::ToggleMute, Some("site")),
            id: site_id,
        },
    ]
}
