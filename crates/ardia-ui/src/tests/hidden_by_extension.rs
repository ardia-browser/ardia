use ardia_state::commands::Command;
use ardia_state::{Action, PageUpdate, TabId};
use gpui::TestAppContext;

use super::support::Browser;
use crate::host::UiHost;
use crate::mock::HostCall;

fn hide(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) {
    browser.act(
        cx,
        Action::UpdatePage {
            tab: tab.clone(),
            update: PageUpdate {
                hidden_by_extension: Some(true),
                ..PageUpdate::default()
            },
        },
    );
}

fn run(browser: &Browser, cx: &mut TestAppContext, id: &str) {
    browser
        .handle
        .update(cx, |view, window, cx| view.run_command(id, window, cx))
        .expect("the window is open");
    cx.run_until_parked();
}

fn shown_on_request(browser: &Browser) -> Vec<Vec<TabId>> {
    browser
        .host
        .take_calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::ShowHiddenTabs(tabs) => Some(tabs),
            _ => None,
        })
        .collect()
}

fn hidden_tabs_row(browser: &Browser) -> Option<String> {
    let state = browser.state();
    crate::omnibox::command_actions(
        &state,
        Some(browser.window.as_str()),
        false,
        browser.host.shows_hidden_tabs(),
    )
    .into_iter()
    .find(|row| row.id == Command::ShowHiddenTabs.id())
    .map(|row| row.title)
}

#[gpui::test]
fn show_hidden_tabs_asks_the_host_to_show_every_hidden_tab_in_the_window(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let a = browser.new_tab(cx, "https://a.example/");
    browser.new_tab(cx, "https://b.example/");
    let c = browser.new_tab(cx, "https://c.example/");
    browser.host.take_calls();
    run(&browser, cx, Command::ShowHiddenTabs.id());
    assert!(shown_on_request(&browser).is_empty(), "nothing hidden");
    hide(&browser, cx, &a);
    hide(&browser, cx, &c);
    run(&browser, cx, Command::ShowHiddenTabs.id());
    assert_eq!(shown_on_request(&browser), vec![vec![a, c]]);
}

#[gpui::test]
fn the_command_bar_offers_show_hidden_tabs_with_a_count_only_while_tabs_are_hidden(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let a = browser.new_tab(cx, "https://a.example/");
    let b = browser.new_tab(cx, "https://b.example/");
    browser.new_tab(cx, "https://c.example/");
    assert_eq!(hidden_tabs_row(&browser), None);
    hide(&browser, cx, &a);
    hide(&browser, cx, &b);
    assert_eq!(
        hidden_tabs_row(&browser).as_deref(),
        Some("Show Hidden Tabs (2)")
    );
    let catalog_only = crate::omnibox::command_actions(&browser.state(), None, false, true);
    assert!(
        !catalog_only
            .iter()
            .any(|row| row.id == Command::ShowHiddenTabs.id())
    );
}

#[gpui::test]
fn a_host_that_cannot_show_hidden_tabs_never_offers_or_runs_show_hidden_tabs(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    browser.host.set_shows_hidden_tabs(false);
    let a = browser.new_tab(cx, "https://a.example/");
    browser.new_tab(cx, "https://b.example/");
    hide(&browser, cx, &a);
    assert_eq!(hidden_tabs_row(&browser), None);
    browser.host.take_calls();
    run(&browser, cx, Command::ShowHiddenTabs.id());
    assert!(shown_on_request(&browser).is_empty());
}

#[gpui::test]
fn window_titles_count_only_listed_tabs(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let a = browser.new_tab(cx, "https://a.example/");
    browser.new_tab(cx, "https://b.example/");
    let title = |browser: &Browser| {
        let state = browser.state();
        let window = state.window(browser.window.as_str()).expect("the window");
        crate::popovers::menu_items::window_title(&state, window)
    };
    assert!(title(&browser).ends_with("& 2 Tabs"), "{}", title(&browser));
    hide(&browser, cx, &a);
    assert!(title(&browser).ends_with("& 1 Tab"), "{}", title(&browser));
}

#[gpui::test]
fn move_tab_down_steps_over_a_hidden_neighbour(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let a = browser.new_tab(cx, "https://a.example/");
    let b = browser.new_tab(cx, "https://b.example/");
    let c = browser.new_tab(cx, "https://c.example/");
    browser.act(cx, Action::ActivateTab { tab: a.clone() });
    hide(&browser, cx, &b);
    run(&browser, cx, Command::MoveTabDown.id());
    let order = browser.state().windows[&browser.window].tab_ids.clone();
    let at = |id: &TabId| order.iter().position(|t| t == id).expect("listed");
    assert!(at(&a) > at(&c), "a moved past c: {order:?}");
}

#[gpui::test]
fn the_open_command_bar_offers_show_hidden_tabs_for_a_tab_hidden_after_it_opened(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let a = browser.new_tab(cx, "https://a.example/");
    let b = browser.new_tab(cx, "https://b.example/");
    browser.new_tab(cx, "https://c.example/");
    browser.keys(cx, "cmd-l");
    hide(&browser, cx, &a);
    browser.typed(cx, "show hidden");
    let offered = |browser: &Browser, cx: &mut TestAppContext| {
        browser.view(cx, |view| {
            assert!(view.panel.is_open(), "the bar stays open");
            view.panel.result.items.iter().find_map(|item| match item {
                ardia_state::omnibox::Suggestion::Action { id, title, .. }
                    if id == Command::ShowHiddenTabs.id() =>
                {
                    Some(title.clone())
                }
                _ => None,
            })
        })
    };
    assert_eq!(
        offered(&browser, cx).as_deref(),
        Some("Show Hidden Tabs (1)")
    );
    hide(&browser, cx, &b);
    browser.keys(cx, "backspace");
    assert_eq!(
        offered(&browser, cx).as_deref(),
        Some("Show Hidden Tabs (2)")
    );
}
