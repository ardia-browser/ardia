use ardia_state::BrowserState;
use ardia_state::commands::Command;
use ardia_state::omnibox::engines::SearchEngine;
use ardia_state::omnibox::suggest::Suggestion;
use ardia_state::shortcuts::{Key, Modifiers, Shortcut};

use gpui::{Context, Window};

use super::{CommandPanel, Disposition, Outcome, PanelKey, PanelMsg};
use crate::primitives::icons::Icon;
use crate::primitives::text_input::{InputEvent, SubmitKind};
use crate::window::browser_window::BrowserWindowView;

pub const KEY_CONTEXT: &str = "CommandPanel";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    Open,
    SwitchToTab,
    OpenInBackground,
    OpenInSplitView,
    CopyUrl,
}

impl RowAction {
    pub fn title(self) -> &'static str {
        match self {
            RowAction::Open => "Open",
            RowAction::SwitchToTab => "Switch to Tab",
            RowAction::OpenInBackground => "Open in Background Tab",
            RowAction::OpenInSplitView => "Open in Split View",
            RowAction::CopyUrl => "Copy URL",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            RowAction::Open => Icon::ArrowUpRight,
            RowAction::SwitchToTab => Icon::ArrowRight,
            RowAction::OpenInBackground => Icon::Tabs,
            RowAction::OpenInSplitView => Icon::Split,
            RowAction::CopyUrl => Icon::Link,
        }
    }

    fn keys(self, copies_row: bool, state: &BrowserState) -> Option<String> {
        let platform = crate::platform::Platform::current();
        let enter = |option, shift| {
            let held = Modifiers {
                option,
                shift,
                ..Modifiers::NONE
            };
            let keys = Shortcut::new(Key::Enter, held);
            let free = state.shortcut_map(platform).holders(&keys).is_empty();
            free.then(|| keys.format(platform))
        };
        match self {
            RowAction::Open | RowAction::SwitchToTab => enter(false, false),
            RowAction::OpenInSplitView => enter(true, !platform.is_mac()),
            RowAction::OpenInBackground => {
                crate::keybindings::hint(state, Command::OpenResultInBackground.id())
            }
            RowAction::CopyUrl => copies_row
                .then(|| crate::keybindings::hint(state, Command::CopyUrl.id()))
                .flatten(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowActionsMsg {
    Toggle,
    Move(i32),
    Hover(usize),
    RunSelected,
    Run(RowAction),
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowActions {
    row_key: String,
    pub selected: usize,
}

pub fn actions_for(row: &Suggestion, can_split: bool) -> Vec<RowAction> {
    if matches!(row, Suggestion::Calc { .. }) || row.url().is_none_or(super::is_bookmarklet) {
        return Vec::new();
    }
    let open = match row {
        Suggestion::Page {
            tab_id: Some(_), ..
        } => RowAction::SwitchToTab,
        _ => RowAction::Open,
    };
    [open, RowAction::OpenInBackground]
        .into_iter()
        .chain(can_split.then_some(RowAction::OpenInSplitView))
        .chain([RowAction::CopyUrl])
        .collect()
}

impl CommandPanel {
    fn actions_row(&self) -> Option<(usize, &Suggestion)> {
        let wanted = &self.row_actions.as_ref()?.row_key;
        self.result
            .items
            .iter()
            .enumerate()
            .find(|(_, row)| &row.key() == wanted)
    }

    pub fn actions_open(&self) -> bool {
        self.actions_row().is_some()
    }

    pub fn offers_actions(&self) -> bool {
        self.chosen()
            .is_some_and(|row| !actions_for(row, self.split_from).is_empty())
    }

    pub fn row_action_list(&self) -> Vec<RowAction> {
        self.actions_row()
            .map(|(_, row)| actions_for(row, self.split_from))
            .unwrap_or_default()
    }

    pub fn row_action_keys(&self, action: RowAction, state: &BrowserState) -> Option<String> {
        action.keys(self.copyable_url().is_some(), state)
    }

    pub(super) fn route_to_row_actions(&mut self, msg: PanelMsg) -> PanelMsg {
        if !self.actions_open() {
            return msg;
        }
        match msg {
            PanelMsg::Key(PanelKey::Next) => PanelMsg::RowActions(RowActionsMsg::Move(1)),
            PanelMsg::Key(PanelKey::Previous) => PanelMsg::RowActions(RowActionsMsg::Move(-1)),
            PanelMsg::Key(_) | PanelMsg::Pick(_) | PanelMsg::Remove(_) | PanelMsg::Go => {
                self.row_actions = None;
                msg
            }
            _ => msg,
        }
    }

    pub fn row_actions_msg(
        &mut self,
        msg: RowActionsMsg,
        engine: &SearchEngine,
        cx: &mut gpui::App,
    ) -> Outcome {
        let actions = self.row_action_list();
        let last = actions.len().saturating_sub(1);
        match msg {
            RowActionsMsg::Toggle => {
                self.row_actions = if self.actions_open() || !self.offers_actions() {
                    None
                } else {
                    self.add_menu = None;
                    self.chosen().map(|row| RowActions {
                        row_key: row.key(),
                        selected: 0,
                    })
                };
            }
            RowActionsMsg::Move(delta) => {
                if let Some(state) = &mut self.row_actions {
                    state.selected = state
                        .selected
                        .saturating_add_signed(delta as isize)
                        .min(last);
                }
            }
            RowActionsMsg::Hover(at) => {
                if let Some(state) = &mut self.row_actions {
                    state.selected = at.min(last);
                }
            }
            RowActionsMsg::RunSelected => {
                let selected = self.row_actions.as_ref().map_or(0, |state| state.selected);
                if let Some(action) = actions.get(selected.min(last)) {
                    return self.run_row_action(*action, engine, cx);
                }
            }
            RowActionsMsg::Run(action) => return self.run_row_action(action, engine, cx),
            RowActionsMsg::Close => self.row_actions = None,
        }
        Outcome::Stay
    }

    fn run_row_action(
        &mut self,
        action: RowAction,
        engine: &SearchEngine,
        cx: &mut gpui::App,
    ) -> Outcome {
        let row = self
            .actions_row()
            .or_else(|| self.selected.zip(self.chosen()))
            .filter(|(_, row)| actions_for(row, self.split_from).contains(&action))
            .map(|(at, row)| (at, row.url().map(str::to_owned)));
        self.row_actions = None;
        let Some((index, Some(url))) = row else {
            return Outcome::Stay;
        };
        match action {
            RowAction::Open | RowAction::SwitchToTab => {
                self.choose(Some(index), Disposition::Current, engine, cx)
            }
            RowAction::OpenInSplitView => self.choose(Some(index), Disposition::Split, engine, cx),
            RowAction::OpenInBackground => Outcome::Background(url),
            RowAction::CopyUrl => {
                Outcome::CopyAndDismiss(ardia_state::omnibox::url::clean_url(&url))
            }
        }
    }
}

impl BrowserWindowView {
    pub(super) fn row_actions_take_input(
        &mut self,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(command) = self.own_return_command(event) {
            self.run_bar_result_command(command, window, cx);
            return true;
        }
        if !self.panel.actions_open() {
            return false;
        }
        let msg = match event {
            InputEvent::Submit(SubmitKind::Plain) => RowActionsMsg::RunSelected,
            InputEvent::Cancel => RowActionsMsg::Close,
            InputEvent::Up => RowActionsMsg::Move(-1),
            InputEvent::Down => RowActionsMsg::Move(1),
            InputEvent::Tab => return true,
            InputEvent::Submit(_) | InputEvent::Changed { .. } => {
                self.panel.row_actions = None;
                return false;
            }
        };
        self.panel_msg(PanelMsg::RowActions(msg), window, cx);
        true
    }

    fn own_return_command(&self, event: &InputEvent) -> Option<Command> {
        let held = Modifiers {
            shift: matches!(event, InputEvent::Submit(SubmitKind::Shift)),
            command: matches!(event, InputEvent::Submit(SubmitKind::Alternate)),
            ..Modifiers::NONE
        };
        if held == Modifiers::NONE {
            return None;
        }
        let map = self
            .state
            .shortcut_map(crate::platform::Platform::current());
        map.holders(&Shortcut::new(Key::Enter, held))
            .iter()
            .filter_map(|id| Command::parse_id(id))
            .map(|(command, _)| command)
            .find(|command| command.acts_on_bar_result())
    }

    pub fn run_bar_result_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let msg = match command {
            Command::OpenResultInBackground => RowActionsMsg::Run(RowAction::OpenInBackground),
            _ => RowActionsMsg::Toggle,
        };
        self.panel_msg(PanelMsg::RowActions(msg), window, cx);
    }

    pub(super) fn open_result_in_background(
        &mut self,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_native_app_url(&url, &url, window, cx) {
            return;
        }
        let profile = self
            .state
            .window(self.window_id.as_str())
            .map(|w| w.profile_id.clone());
        let tab = ardia_state::NewTab {
            url: Some(url),
            profile,
            background: true,
            ..ardia_state::NewTab::default()
        };
        let window_id = self.window_id.clone();
        self.dispatch(
            ardia_state::Action::NewTab {
                window: window_id,
                tab,
            },
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str, tab: bool) -> Suggestion {
        Suggestion::Page {
            url: url.into(),
            title: "Example".into(),
            favicon: None,
            tab_id: tab.then(|| ardia_state::TabId::new("t1")),
            bookmarked: false,
            visited: true,
        }
    }

    #[test]
    fn a_page_offers_split_view_only_beside_another_page() {
        let row = page("https://example.com/", false);
        assert_eq!(
            actions_for(&row, true),
            [
                RowAction::Open,
                RowAction::OpenInBackground,
                RowAction::OpenInSplitView,
                RowAction::CopyUrl,
            ]
        );
        assert!(!actions_for(&row, false).contains(&RowAction::OpenInSplitView));
    }

    #[test]
    fn an_open_tab_switches_first() {
        let row = page("https://example.com/", true);
        assert_eq!(actions_for(&row, true)[0], RowAction::SwitchToTab);
    }

    #[test]
    fn commands_and_bookmarklets_offer_no_page_actions() {
        let command = Suggestion::Action {
            id: "newTab".into(),
            title: "New Tab".into(),
            hint: None,
            icon: None,
        };
        assert!(actions_for(&command, true).is_empty());
        for script in ["javascript:void(0)", "JavaScript:alert(1)", " javascript:1"] {
            assert!(
                actions_for(&page(script, false), true).is_empty(),
                "{script}"
            );
        }
    }

    #[test]
    fn a_calculation_offers_no_page_actions() {
        let calc = Suggestion::Calc {
            expression: "2+2".into(),
            value: "4".into(),
            url: "https://www.google.com/search?q=2%2B2".into(),
        };
        assert!(actions_for(&calc, true).is_empty());
    }
}
