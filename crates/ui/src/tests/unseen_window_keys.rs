use gpui::TestAppContext;
use state::commands::Command;
use state::platform::Platform;
use state::settings::SettingsPatch;

use crate::mock::HostCall;
use crate::tests::support::Browser;
use crate::window::lost_screen::WindowSight;

#[test]
fn only_new_tab_and_close_tab_can_reveal_a_window_and_only_close_tab_stops() {
    use crate::window::command_home::{UnseenWindowAction, unseen_window_action};

    for &command in Command::ALL {
        let expected = match command {
            Command::NewTab => Some(UnseenWindowAction::ShowAndRun),
            Command::CloseTab => Some(UnseenWindowAction::ShowOnly),
            _ => None,
        };
        assert_eq!(unseen_window_action(command.id()), expected, "{command:?}");
    }
}

fn raised(browser: &Browser) -> usize {
    browser
        .host
        .take_calls()
        .iter()
        .filter(|call| matches!(call, HostCall::RaiseWindow(window) if *window == browser.window))
        .count()
}

fn on_another_desktop(browser: &Browser) {
    browser.host.set_window_sight(WindowSight::Hidden);
    browser.host.take_calls();
}

#[gpui::test]
fn the_first_close_tab_on_an_unseen_window_only_shows_it(cx: &mut TestAppContext) {
    let browser = Browser::open_on(cx, Platform::Mac);
    let tab = browser.new_tab(cx, "https://two.example/");
    on_another_desktop(&browser);
    browser.keys(cx, "cmd-w");
    assert!(
        browser.state().tab(tab.as_str()).is_some(),
        "cmd-w closed a tab in a window nobody can see"
    );
    assert_eq!(raised(&browser), 1);
    browser.host.set_window_sight(WindowSight::Shown);
    browser.keys(cx, "cmd-w");
    assert!(browser.state().tab(tab.as_str()).is_none());
    assert_eq!(raised(&browser), 0);
}

#[gpui::test]
fn other_keys_act_as_before_in_an_unseen_window(cx: &mut TestAppContext) {
    let browser = Browser::open_on(cx, Platform::Mac);
    browser.new_tab(cx, "https://two.example/");
    on_another_desktop(&browser);
    for keys in ["cmd-r", "cmd-l", "cmd-f", "ctrl-tab"] {
        browser.keys(cx, keys);
        assert_eq!(raised(&browser), 0, "{keys} raised the window");
    }
}

#[gpui::test]
fn new_tab_brings_an_unseen_window_into_view(cx: &mut TestAppContext) {
    let browser = Browser::open_on(cx, Platform::Mac);
    browser.patch(cx, SettingsPatch::new().set("newTabOpens", "commandBar"));
    on_another_desktop(&browser);
    browser.keys(cx, "cmd-t");
    assert_eq!(
        raised(&browser),
        1,
        "cmd-t left the window where nobody sees it"
    );
    assert!(browser.view(cx, |view| view.panel.is_open()));
}
