use std::sync::Arc;

use ardia_state::settings::SettingsPatch;
use gpui::{AnyWindowHandle, KeyDownEvent, Keystroke, PlatformInput, TestAppContext, WindowHandle};

use super::support::{Browser, OpenWindow, click_selector, send_settings_command as send};
use crate::UiHost;
use crate::mock::MockUiHost;
use crate::msg::Msg;
use crate::settings::SettingsWindowView;

fn settings_over(browser: &Browser, cx: &mut TestAppContext) -> WindowHandle<SettingsWindowView> {
    let host: Arc<dyn UiHost> = browser.host.clone();
    let settings = super::support::settings_window(cx, host);
    cx.run_until_parked();
    settings
}

fn press(window: AnyWindowHandle, cx: &mut TestAppContext, keys: &'static str, is_held: bool) {
    let event = PlatformInput::KeyDown(KeyDownEvent {
        keystroke: Keystroke::parse(keys).expect("keys"),
        is_held,
        prefer_character_input: false,
    });
    window
        .update(cx, |_, window, cx| window.dispatch_event(event, cx))
        .expect("the window is open");
    cx.run_until_parked();
}

fn is_open(settings: WindowHandle<SettingsWindowView>, cx: &TestAppContext) -> bool {
    cx.windows().contains(&settings.into())
}

fn set_close_tab(host: &MockUiHost, cx: &mut TestAppContext, keys: &[&str]) {
    host.dispatch(crate::settings::panes::update_settings(
        SettingsPatch::new().set("shortcuts", serde_json::json!({ "closeTab": keys })),
    ));
    let state = host.store().snapshot();
    cx.update(|cx| crate::keybindings::sync(&state, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn ctrl_w_closes_settings_and_held_down_no_tab_behind_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.run(cx, "duplicateTab");
    browser.run(cx, "duplicateTab");
    let tabs = browser.state().tabs.len();
    for in_the_search_field in [false, true] {
        let settings = settings_over(&browser, cx);
        if in_the_search_field {
            send(cx, settings, "findInPage");
        }
        press(settings.into(), cx, "ctrl-w", false);
        assert!(
            !is_open(settings, cx),
            "in the field: {in_the_search_field}"
        );
        for _ in 0..5 {
            press(browser.handle.into(), cx, "ctrl-w", true);
        }
        assert_eq!(browser.state().tabs.len(), tabs);
    }
    press(browser.handle.into(), cx, "ctrl-w", false);
    assert_eq!(
        browser.state().tabs.len(),
        tabs - 1,
        "a new press still closes a tab"
    );
}

#[gpui::test]
fn ctrl_w_is_recorded_as_a_shortcut_and_searched_for_instead(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let settings = settings_over(&browser, cx);
    settings.with_view(cx, |view, window, cx| {
        view.handle(Msg::Recording(Some("closeTab".into())), window, cx)
    });
    press(settings.into(), cx, "ctrl-w", false);
    press(settings.into(), cx, "ctrl-w", true);
    assert!(is_open(settings, cx), "still held after it was recorded");
    settings.read_view(cx, |view, _| assert!(view.recording().is_none()));

    send(cx, settings, "keyboardShortcuts");
    click_selector(cx, settings.into(), "shortcuts-key-search");
    press(settings.into(), cx, "ctrl-w", false);
    assert!(is_open(settings, cx));
    let found = settings.read_view(cx, |view, _| view.shortcut_query.clone());
    assert_eq!(found, "Ctrl+W");
}

#[gpui::test]
fn a_changed_or_removed_close_tab_shortcut_counts_in_settings(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let settings = settings_over(&browser, cx);
    set_close_tab(&browser.host, cx, &[]);
    press(settings.into(), cx, "ctrl-w", false);
    assert!(is_open(settings, cx), "removed");
    set_close_tab(&browser.host, cx, &["y", "command", "shift"]);
    press(settings.into(), cx, "ctrl-w", false);
    assert!(is_open(settings, cx), "the old key");
    press(settings.into(), cx, "ctrl-shift-y", false);
    assert!(!is_open(settings, cx), "the new key");
}

#[gpui::test]
fn ctrl_w_held_since_a_browser_window_leaves_settings_open(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.run(cx, "duplicateTab");
    let settings = settings_over(&browser, cx);
    press(browser.handle.into(), cx, "ctrl-w", false);
    press(settings.into(), cx, "ctrl-w", true);
    assert!(is_open(settings, cx));
    press(settings.into(), cx, "ctrl-w", false);
    assert!(!is_open(settings, cx), "a new press closes it");
}
