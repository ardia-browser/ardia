use ardia_state::commands::Command;
use ardia_state::model::TabLayout;
use ardia_state::tabs_around::TabsAround;
use ardia_state::{Action, BrowserState, TabId};
use gpui::{Context, Window};

use crate::window::browser_window::BrowserWindowView;

pub const CLOSE_AROUND: [Command; 3] = [
    Command::CloseOtherTabs,
    Command::CloseTabsBelow,
    Command::CloseTabsAbove,
];

pub fn title(command: Command, layout: TabLayout) -> &'static str {
    match (command, layout) {
        (Command::CloseTabsAbove, TabLayout::Top) => "Close Tabs to the Left",
        (Command::CloseTabsBelow, TabLayout::Top) => "Close Tabs to the Right",
        _ => command.title(None),
    }
}

pub fn tabs_to_close(state: &BrowserState, window: &str, command: Command) -> Vec<TabId> {
    let around = TabsAround::current(state, window);
    match command {
        Command::CloseOtherTabs => around.others,
        Command::CloseTabsAbove => around.above,
        Command::CloseTabsBelow => around.below,
        _ => Vec::new(),
    }
}

impl BrowserWindowView {
    pub(super) fn close_tabs_around(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs = tabs_to_close(&self.state, self.window_id.as_str(), command);
        if tabs.is_empty() {
            return;
        }
        self.dispatch(
            Action::CloseTabs {
                tabs,
                last_closes_window: false,
            },
            window,
            cx,
        );
        if !self.selected_tabs().is_empty() {
            self.dispatch(
                Action::SelectTabs {
                    window: self.window_id.clone(),
                    tabs: Vec::new(),
                },
                window,
                cx,
            );
        }
    }
}
