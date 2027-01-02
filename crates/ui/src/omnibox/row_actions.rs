use state::BrowserState;
use state::commands::Command;
use state::omnibox::engines::SearchEngine;
use state::omnibox::suggest::Suggestion;
use state::shortcuts::{Key, Modifiers, Shortcut};
use state::windows::NewTabTarget;

use gpui::{Context, Window};

use super::{CommandPanel, Disposition, Outcome, PanelKey, PanelMsg};
use crate::primitives::icons::Icon;
use crate::primitives::text_input::{InputEvent, SubmitKind, copy_text};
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
            RowAction::CopyUrl => state
                .shortcut_map(platform)
                .primary(Command::CopyUrl.id())
                .filter(|keys| copies_row && !field_takes(keys))
                .and_then(|_| crate::keybindings::hint(state, Command::CopyUrl.id())),
        }
    }
}

pub(crate) fn field_takes(keys: &Shortcut) -> bool {
    keys.text_field_takes_first(crate::platform::Platform::current())
        || crate::primitives::text_input::bindings()
            .iter()
            .filter_map(|binding| binding.keystrokes().first())
            .any(|stroke| crate::settings::shortcut_of(stroke.inner()).as_ref() == Some(keys))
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

pub(super) fn row_identity(row: &Suggestion) -> String {
    match row {
        Suggestion::Page {
            tab_id: Some(tab), ..
        } => format!("tab:{}", tab.as_str()),
        Suggestion::Provider {
            provider_id, url, ..
        } => format!("provider:{provider_id}:{url}"),
        _ => row.key(),
    }
}

impl CommandPanel {
    fn actions_row(&self) -> Option<(usize, &Suggestion)> {
        let wanted = &self.row_actions.as_ref()?.row_key;
        self.result
            .items
            .iter()
            .enumerate()
            .find(|(_, row)| &row_identity(row) == wanted)
    }

    pub fn actions_open(&self) -> bool {
        self.actions_row().is_some()
    }

    pub(super) fn keep_actions_on_their_row(&mut self) {
        match self.actions_row().map(|(at, _)| at) {
            Some(at) => self.set_selection(Some(at)),
            None => self.row_actions = None,
        }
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
        if !matches!(
            msg,
            PanelMsg::RowsHovered(_) | PanelMsg::RowActions(RowActionsMsg::Hover(_))
        ) {
            self.copying = None;
        }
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
                        row_key: row_identity(row),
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
            RowAction::CopyUrl => Outcome::CopyAndDismiss(state::omnibox::url::clean_url(&url)),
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
        self.panel.copying = None;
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

    pub(super) fn copy_and_dismiss(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pastes = self.panel.input.read(cx).pastes_begun();
        self.panel.copying = Some(text.clone());
        copy_text(text.clone(), self, window, cx, move |view, window, cx| {
            let pasted = view.panel.input.read(cx).pastes_begun() != pastes;
            if view.panel.copying.as_ref() == Some(&text) && !pasted {
                view.dismiss_bar(window, cx);
            }
        });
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

    fn background_tab(&self) -> state::NewTab {
        match &self.panel.new_tab {
            Some(NewTabTarget::Group(group)) => state::NewTab {
                group: Some(group.clone()),
                ..state::NewTab::default()
            },
            None if !self.panel.is_hero() => state::NewTab::default(),
            _ => state::NewTab::by_command(),
        }
    }

    pub(super) fn open_result_in_background(
        &mut self,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placed = self.background_tab();
        self.dismiss_bar(window, cx);
        if self.open_native_app_url(&url, &url, window, cx) {
            return;
        }
        let profile = self
            .state
            .window(self.window_id.as_str())
            .map(|w| w.profile_id.clone());
        let tab = state::NewTab {
            url: Some(url),
            profile,
            background: true,
            ..placed
        };
        let window_id = self.window_id.clone();
        self.dispatch(
            state::Action::NewTab {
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
            tab_id: tab.then(|| state::TabId::new("t1")),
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

    #[derive(Clone, Copy, Debug)]
    enum Step {
        List(RowActionsMsg),
        Key(PanelKey),
        Pick,
        Rows(usize),
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Shown {
        rows: usize,
        highlighted: Option<usize>,
        list: Option<RowActions>,
    }

    const ACTIONS: [RowAction; 5] = [
        RowAction::Open,
        RowAction::SwitchToTab,
        RowAction::OpenInBackground,
        RowAction::OpenInSplitView,
        RowAction::CopyUrl,
    ];

    fn provider(url: &str) -> Suggestion {
        Suggestion::Provider {
            provider_id: "docs".into(),
            provider: "Docs".into(),
            title: "guide".into(),
            url: url.into(),
            subtitle: None,
            icon: None,
        }
    }

    #[test]
    fn provider_results_on_one_page_stay_apart() {
        let rows = [
            provider("https://docs.example/guide"),
            provider("https://docs.example/guide#install"),
        ];
        let held = super::super::held_key(&rows, 1, "guide");
        assert_eq!(super::super::held_index(&rows, held.as_deref()), Some(1));
    }

    fn row_sets() -> [Vec<Suggestion>; 6] {
        let (first, tab) = (
            page("https://a.example/", false),
            page("https://b.example/", true),
        );
        let mut same_page = page("https://b.example/#part", true);
        if let Suggestion::Page { tab_id, .. } = &mut same_page {
            *tab_id = Some(state::TabId::new("t2"));
        }
        let command = Suggestion::Action {
            id: "newTab".into(),
            title: "New Tab".into(),
            hint: None,
            icon: None,
        };
        [
            vec![
                first.clone(),
                tab.clone(),
                same_page.clone(),
                command.clone(),
            ],
            vec![same_page, tab, first.clone()],
            vec![first],
            vec![command],
            vec![
                provider("https://docs.example/guide"),
                provider("https://docs.example/guide#install"),
            ],
            Vec::new(),
        ]
    }

    fn take_step(panel: &mut CommandPanel, step: Step, cx: &mut gpui::App) -> Outcome {
        let engine = crate::omnibox::provider_queries::window_search_engine(
            &BrowserState::default(),
            &state::WindowId::new("w1"),
        );
        let msg = match step {
            Step::Rows(set) => {
                let rows = crate::omnibox::WaitingRows {
                    key: "same query".into(),
                    result: state::omnibox::suggest::SuggestionResult {
                        items: row_sets()[set].clone(),
                        ..Default::default()
                    },
                    completion: String::new(),
                    offered: None,
                };
                panel.show_rows(rows, cx);
                return Outcome::Stay;
            }
            Step::List(msg) => PanelMsg::RowActions(msg),
            Step::Key(key) => PanelMsg::Key(key),
            Step::Pick => PanelMsg::Pick(0),
        };
        match panel.route_to_row_actions(msg) {
            PanelMsg::RowActions(msg) => panel.row_actions_msg(msg, &engine, cx),
            PanelMsg::Key(PanelKey::Next) => {
                panel.move_by(1, cx);
                Outcome::Stay
            }
            PanelMsg::Key(PanelKey::Previous) => {
                panel.move_by(-1, cx);
                Outcome::Stay
            }
            PanelMsg::Pick(at) => panel.choose(Some(at), Disposition::Current, &engine, cx),
            other => panic!("{other:?} is not part of the walk"),
        }
    }

    fn ran(action: RowAction, row: &Suggestion) -> Outcome {
        let url = row.url().expect("a page").to_owned();
        let go = |disposition| Outcome::Go {
            url: url.clone(),
            disposition,
        };
        match action {
            RowAction::Open => go(Disposition::Current),
            RowAction::OpenInSplitView => go(Disposition::Split),
            RowAction::OpenInBackground => Outcome::Background(url),
            RowAction::CopyUrl => Outcome::CopyAndDismiss(url),
            RowAction::SwitchToTab => Outcome::Switch {
                tab: match row {
                    Suggestion::Page { tab_id, .. } => tab_id.clone().expect("an open tab"),
                    other => panic!("{other:?} is not a tab"),
                },
                url,
                disposition: Disposition::Current,
            },
        }
    }

    fn check_step(before: &Shown, step: Step, after: &Shown, outcome: &Outcome, split: bool) {
        let sets = row_sets();
        let row_of = |shown: &Shown| {
            let list = shown.list.as_ref()?;
            let mut rows = (sets[shown.rows].iter()).filter(|r| row_identity(r) == list.row_key);
            let row = rows.next();
            assert!(rows.next().is_none(), "an open list belongs to one row");
            Some(row.expect("an open list belongs to a row that is shown"))
        };
        let highlighted = before.highlighted.and_then(|at| sets[before.rows].get(at));
        let (was, is) = (row_of(before), row_of(after));
        if let (Some(row), Some(list)) = (is, &after.list) {
            assert!(list.selected < actions_for(row, split).len());
            let toggled = matches!(step, Step::List(RowActionsMsg::Toggle));
            assert_eq!(was.is_none(), toggled, "only Actions opens the list");
            let marked = after.highlighted.and_then(|at| sets[after.rows].get(at));
            assert_eq!(marked, Some(row), "the list and the highlight agree");
        }
        let run = match step {
            Step::List(RowActionsMsg::Run(action)) => was.or(highlighted).map(|row| (row, action)),
            Step::List(RowActionsMsg::RunSelected) => was.map(|row| {
                let at = before.list.as_ref().expect("open").selected;
                (row, actions_for(row, split)[at])
            }),
            _ => None,
        };
        let run = run.filter(|(row, action)| actions_for(row, split).contains(action));
        if !matches!(step, Step::Pick) {
            let wanted = run.map_or(Outcome::Stay, |(row, action)| ran(action, row));
            assert_eq!(*outcome, wanted);
        }
        let selected = |shown: &Shown| shown.list.as_ref().map(|list| list.selected);
        let last = was.map_or(0, |row| actions_for(row, split).len() - 1);
        let at = selected(before);
        let wanted = match step {
            Step::List(RowActionsMsg::Toggle) => highlighted
                .filter(|row| was.is_none() && !actions_for(row, split).is_empty())
                .map(|_| 0),
            Step::List(RowActionsMsg::Move(1)) | Step::Key(PanelKey::Next) => {
                at.map(|at| (at + 1).min(last))
            }
            Step::List(RowActionsMsg::Move(_)) | Step::Key(_) => at.map(|at| at.saturating_sub(1)),
            Step::List(RowActionsMsg::Hover(to)) => at.map(|_| to.min(last)),
            Step::Rows(set) => at.filter(|_| {
                let key = &before.list.as_ref().expect("open").row_key;
                sets[set].iter().any(|row| &row_identity(row) == key)
            }),
            Step::List(_) | Step::Pick => None,
        };
        assert_eq!(selected(after), wanted);
        let moves_rows = matches!(step, Step::Rows(_) | Step::Pick)
            || (was.is_none() && matches!(step, Step::Key(_)));
        assert!(moves_rows || before.highlighted == after.highlighted);
    }

    #[gpui::test]
    fn every_reachable_state_of_the_list_keeps_its_rules(cx: &mut gpui::TestAppContext) {
        let list = [
            RowActionsMsg::Toggle,
            RowActionsMsg::Move(1),
            RowActionsMsg::Move(-1),
            RowActionsMsg::Hover(1),
            RowActionsMsg::Hover(9),
            RowActionsMsg::RunSelected,
            RowActionsMsg::Close,
        ];
        let steps: Vec<Step> = (list.into_iter().map(Step::List))
            .chain(ACTIONS.map(|action| Step::List(RowActionsMsg::Run(action))))
            .chain([PanelKey::Next, PanelKey::Previous].map(Step::Key))
            .chain([Step::Pick])
            .chain((0..row_sets().len()).map(Step::Rows))
            .collect();
        for split in [false, true] {
            let mut seen = vec![Shown {
                rows: 0,
                highlighted: Some(0),
                list: None,
            }];
            let mut at = 0;
            while let Some(before) = seen.get(at).cloned() {
                at += 1;
                for step in &steps {
                    let mut panel = cx.update(CommandPanel::new);
                    panel.split_from = split;
                    let outcome = cx.update(|cx| {
                        take_step(&mut panel, Step::Rows(before.rows), cx);
                        panel.set_selection(before.highlighted);
                        panel.row_actions = before.list.clone();
                        take_step(&mut panel, *step, cx)
                    });
                    let after = Shown {
                        rows: match step {
                            Step::Rows(set) => *set,
                            _ => before.rows,
                        },
                        highlighted: panel.selected,
                        list: panel.row_actions,
                    };
                    check_step(&before, *step, &after, &outcome, split);
                    if !seen.contains(&after) {
                        seen.push(after);
                    }
                }
            }
            for row in &row_sets()[0][..3] {
                let most = (seen.iter().filter_map(|shown| shown.list.as_ref()))
                    .filter(|list| list.row_key == row_identity(row))
                    .map(|list| list.selected + 1)
                    .max();
                assert_eq!(most, Some(actions_for(row, split).len()));
            }
        }
    }
}
