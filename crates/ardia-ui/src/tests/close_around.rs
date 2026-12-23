use ardia_state::TabId;
use ardia_state::commands::Command;
use ardia_state::model::{TabLayout, TabPin};
use ardia_state::tabs_around::TabsAround;
use gpui::TestAppContext;

use super::support::{Browser, setting, window_of};
use crate::popovers::context_menu::{MenuEntry, MenuItem, find};
use crate::popovers::menu_items::{multi_tab_menu, tab_or_selection};
use crate::window::close_around::{CLOSE_AROUND, title};

struct Row {
    browser: Browser,
    pinned: TabId,
    tabs: Vec<TabId>,
}

fn row_of_five(cx: &mut TestAppContext) -> Row {
    let browser = Browser::open(cx);
    let pinned = browser.active();
    browser.set_pin(cx, &pinned, Some(TabPin::Row));
    let mut tabs: Vec<TabId> = ["a", "b", "c", "d", "e"]
        .map(|name| browser.new_tab(cx, &format!("https://{name}.example/")))
        .to_vec();
    let state = browser.state();
    let listed: Vec<TabId> = state
        .view_tabs(browser.window.as_str(), None)
        .into_iter()
        .map(|tab| tab.id.clone())
        .collect();
    tabs.sort_by_key(|tab| listed.iter().position(|id| id == tab));
    browser.activate_tab(cx, &tabs[2]);
    Row {
        browser,
        pinned,
        tabs,
    }
}

impl Row {
    fn left(&self) -> Vec<usize> {
        let state = self.browser.state();
        assert!(state.tab(self.pinned.as_str()).is_some(), "pins stay open");
        (0..self.tabs.len())
            .filter(|&at| state.tab(self.tabs[at].as_str()).is_some())
            .collect()
    }

    fn menu_item(&self, path: &[&str]) -> MenuItem {
        let state = self.browser.state();
        let entries = tab_or_selection(
            &state,
            &window_of(&self.browser, &state),
            &self.browser.active(),
        );
        match find(&entries, path) {
            Some(MenuEntry::Item(item)) => item.clone(),
            other => panic!("{path:?}: {other:?}"),
        }
    }
}

#[gpui::test]
fn each_command_closes_its_side_of_the_current_tab(cx: &mut TestAppContext) {
    for (command, left) in [
        ("closeOtherTabs", vec![2]),
        ("closeTabsAbove", vec![2, 3, 4]),
        ("closeTabsBelow", vec![0, 1, 2]),
    ] {
        let row = row_of_five(cx);
        row.browser.run(cx, command);
        assert_eq!(row.left(), left, "{command}");
        assert_eq!(row.browser.active(), row.tabs[2], "{command}");
        row.browser.run(cx, command);
        assert_eq!(row.left(), left, "{command} again has nothing to close");
    }
}

#[gpui::test]
fn a_selection_is_kept_whole(cx: &mut TestAppContext) {
    for (command, left) in [
        ("closeOtherTabs", vec![1, 3]),
        ("closeTabsAbove", vec![1, 2, 3, 4]),
        ("closeTabsBelow", vec![0, 1, 2, 3]),
    ] {
        let row = row_of_five(cx);
        row.browser.activate_tab(cx, &row.tabs[3]);
        row.browser
            .select_tabs(cx, vec![row.tabs[3].clone(), row.tabs[1].clone()]);
        row.browser.run(cx, command);
        assert_eq!(row.left(), left, "{command}");
        let state = row.browser.state();
        assert!(
            window_of(&row.browser, &state).chrome.selection.is_empty(),
            "{command} ends the selection, so the next Close Tab closes one tab"
        );
    }
}

#[gpui::test]
fn from_a_pinned_tab_only_close_others_has_tabs_to_close(cx: &mut TestAppContext) {
    for (command, left) in [
        ("closeTabsAbove", vec![0, 1, 2, 3, 4]),
        ("closeTabsBelow", vec![0, 1, 2, 3, 4]),
        ("closeOtherTabs", vec![]),
    ] {
        let row = row_of_five(cx);
        row.browser.activate_tab(cx, &row.pinned);
        row.browser.run(cx, command);
        assert_eq!(row.left(), left, "{command}");
        assert_eq!(row.browser.active(), row.pinned, "{command}");
    }
}

#[gpui::test]
fn a_bound_key_closes_the_other_tabs_and_shows_in_the_tab_menus(cx: &mut TestAppContext) {
    let row = row_of_five(cx);
    let others = ["Close Tabs", "Close Other Tabs"];
    assert_eq!(row.menu_item(&others).shortcut, None, "no key by default");
    setting(
        &row.browser,
        cx,
        "shortcuts",
        serde_json::json!({ "closeOtherTabs": ["y", "command", "option"] }),
    );
    let hint = row.menu_item(&others).shortcut;
    assert!(hint.is_some());
    let state = row.browser.state();
    let selected = multi_tab_menu(&state, &window_of(&row.browser, &state), &row.tabs[..2]);
    match find(&selected, &["Close Other Tabs"]) {
        Some(MenuEntry::Item(item)) => assert_eq!(item.shortcut, hint),
        other => panic!("{other:?}"),
    }
    row.browser.keys(cx, "alt-cmd-y");
    assert_eq!(row.left(), [2]);
}

#[gpui::test]
fn the_tab_menu_closes_what_the_command_closes(cx: &mut TestAppContext) {
    let row = row_of_five(cx);
    for layout in [TabLayout::Sidebar, TabLayout::Top] {
        row.browser.set_tab_layout(cx, layout);
        let state = row.browser.state();
        let around = TabsAround::current(&state, row.browser.window.as_str());
        for command in CLOSE_AROUND {
            let item = row.menu_item(&["Close Tabs", title(command, layout)]);
            let Some(crate::msg::Msg::Store(ardia_state::Action::CloseTabs { tabs, .. })) =
                item.msgs.first()
            else {
                panic!("{command:?}: {:?}", item.msgs);
            };
            assert_eq!(*tabs, around.closed_by(command), "{command:?}");
        }
    }
    assert_eq!(
        CLOSE_AROUND.map(|command| title(command, TabLayout::Top)),
        [
            "Close Other Tabs",
            "Close Tabs to the Right",
            "Close Tabs to the Left"
        ]
    );
    assert_eq!(
        title(Command::CloseTabsAbove, TabLayout::Sidebar),
        "Close Tabs Above"
    );
}
