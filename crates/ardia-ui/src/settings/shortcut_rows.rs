use ardia_state::BrowserState;
use ardia_state::commands::{COMMANDS, Command};
use ardia_state::shortcuts::{Key, Modifiers, Platform, Shortcut};
use gpui::{Keystroke, SharedString};

use crate::settings::panes::{menu_position, profile_shortcut_rows};

const EXPANDED: [Command; 2] = [Command::TabSwitcher, Command::SelectTab];

const LISTED_BESIDE: [(Command, Command); 3] = [
    (Command::SearchWithLittleArdia, Command::NewLittleArdia),
    (Command::ShowActions, Command::FocusCommandBar),
    (Command::OpenResultInBackground, Command::FocusCommandBar),
];

pub(crate) fn menu_anchor(id: &str) -> &str {
    LISTED_BESIDE
        .iter()
        .find(|(command, _)| command.id() == id)
        .map_or(id, |(_, beside)| beside.id())
}

pub(super) fn listed_per_variant(id: &str) -> bool {
    EXPANDED.iter().any(|command| command.id() == id)
}

pub(crate) fn has_default(state: &BrowserState, id: &str) -> Option<bool> {
    let (command, arg) =
        Command::parse_id(id).filter(|(command, _)| command.refusal().is_none())?;
    let spec = command.spec();
    if EXPANDED.contains(&command) {
        return Some(!spec.variant(arg)?.keys.is_empty());
    }
    if arg.is_some() {
        let index = crate::keybindings::profile_shortcut_index(state, id)?;
        return Some(index < ardia_state::shortcuts::PROFILE_SHORTCUTS);
    }
    Some(!spec.keys.is_empty())
}

pub(crate) fn takes_mouse(state: &BrowserState, id: &str) -> bool {
    let bar_result = Command::parse_id(id).is_some_and(|(it, _)| it.acts_on_bar_result());
    !bar_result && has_default(state, id).is_some()
}

pub(super) fn recorded(id: &str, keystroke: &Keystroke) -> Option<Shortcut> {
    let shift_return = keystroke.key == "enter" && keystroke.modifiers == gpui::Modifiers::shift();
    let bar_result = Command::parse_id(id).is_some_and(|(it, _)| it.acts_on_bar_result());
    if !(shift_return && bar_result) {
        return super::shortcut_of(keystroke)
            .filter(|keys| !(bar_result && taken_before_the_bar(keystroke, keys)));
    }
    let shift = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    Some(Shortcut::new(Key::Enter, shift))
}

fn taken_before_the_bar(keystroke: &Keystroke, keys: &Shortcut) -> bool {
    let platform = Platform::current();
    let command_only = Modifiers {
        shift: keys.modifiers.shift,
        ..Modifiers::COMMAND
    };
    let switches_windows = platform.is_mac()
        && matches!(keys.key, Key::Char('`' | '~'))
        && keys.modifiers == command_only;
    let edits_the_field = keys.key != Key::Enter
        && crate::primitives::text_input::bindings()
            .iter()
            .any(|binding| {
                binding.match_keystrokes(std::slice::from_ref(keystroke)) == Some(false)
            });
    switches_windows || edits_the_field || keys.text_field_takes_first(platform)
}

pub(super) fn command_rows(
    platform: Platform,
) -> impl Iterator<Item = ((usize, usize), SharedString, SharedString)> {
    COMMANDS
        .iter()
        .filter(move |spec| spec.offered_on(platform))
        .filter(|spec| !listed_per_variant(spec.command.id()))
        .map(|spec| {
            let id = spec.command.id();
            let after_anchor = if menu_anchor(id) == id { 1 } else { 2 };
            (
                (menu_position(menu_anchor(id)), after_anchor),
                SharedString::new_static(id),
                SharedString::new_static(spec.title),
            )
        })
}

pub(super) fn expanded_rows(
    state: &BrowserState,
) -> impl Iterator<Item = ((usize, usize), SharedString, SharedString)> {
    let profiles_at = menu_position(Command::NextProfile.id());
    EXPANDED
        .into_iter()
        .flat_map(|command| {
            command.spec().variants.iter().map(move |variant| {
                let id = format!("{}:{}", command.id(), variant.arg);
                (
                    (menu_position(&id), 1),
                    SharedString::from(id),
                    SharedString::new_static(variant.title),
                )
            })
        })
        .chain(
            profile_shortcut_rows(state)
                .into_iter()
                .map(move |(id, title)| ((profiles_at, 0), id, title)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_list_every_command_a_platform_runs_and_none_it_refuses() {
        for platform in Platform::ALL {
            let rows: Vec<SharedString> = command_rows(platform).map(|(_, id, _)| id).collect();
            for command in Command::ALL {
                assert_eq!(
                    rows.iter().any(|id| id.as_ref() == command.id()),
                    command.refusal_on(platform).is_none() && !listed_per_variant(command.id()),
                    "{platform:?} {command:?}"
                );
            }
        }
    }

    #[test]
    fn bar_result_commands_refuse_keys_that_never_reach_the_bar() {
        let mac = Platform::current() == Platform::Mac;
        let everywhere = [
            ("showActions", "alt-j", !mac),
            ("openResultInBackground", "alt-shift-j", !mac),
            ("showActions", "alt-enter", true),
            ("showActions", "ctrl-alt-j", true),
            ("newTab", "alt-j", true),
            ("showActions", "ctrl-k", !mac),
            ("newTab", "ctrl-k", true),
            ("openResultInBackground", "ctrl-a", false),
            ("showActions", "ctrl-backspace", false),
        ];
        let mac_only = [
            ("showActions", "cmd-`", false),
            ("showActions", "cmd-shift-`", false),
            ("showActions", "cmd-~", false),
            ("openResultInBackground", "cmd-~", false),
            ("newTab", "cmd-~", true),
            ("showActions", "cmd-k", true),
            ("openResultInBackground", "cmd-enter", true),
        ];
        let mac_only = mac_only.into_iter().filter(|_| mac);
        for (id, keys, taken) in everywhere.into_iter().chain(mac_only) {
            let pressed = Keystroke::parse(keys).expect("keys");
            assert_eq!(recorded(id, &pressed).is_some(), taken, "{id} {keys}");
        }
    }
}
