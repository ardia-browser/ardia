use ardia_state::Action;
use ardia_state::commands::Command;
use ardia_state::model::TabLayout;
use ardia_state::tabs_around::TabsAround;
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

impl BrowserWindowView {
    pub(super) fn close_tabs_around(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let around = TabsAround::current(&self.state, self.window_id.as_str());
        let tabs = around.closed_by(command);
        if tabs.is_empty() {
            return;
        }
        self.dispatch(
            Action::CloseTabs {
                tabs: tabs.to_vec(),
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
