use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, TabId};
use gpui::TestAppContext;

use super::support::{Browser, tab_row_selector};
use crate::sidebar::compact_address::{self, Phase};

fn open_with_style(cx: &mut TestAppContext, style: &str) -> Browser {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("tabAddressStyle", style),
            from_sync: false,
        },
    );
    browser
}

fn phase(browser: &Browser, cx: &mut TestAppContext) -> Option<Phase> {
    browser.view(cx, |view| {
        view.ui().compact_address.as_ref().map(|state| state.phase)
    })
}

fn panel_open(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.view(cx, |view| view.panel.is_open())
}

fn rename_open(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.view(cx, |view| view.ui().rename.is_some())
}

fn page_press(browser: &Browser, cx: &mut TestAppContext) {
    compact_address::note_page_press(browser.window.as_str());
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.sync_store(window, cx);
            window.refresh();
        })
        .expect("the window is open");
    cx.run_until_parked();
}

#[gpui::test]
fn a_page_press_returns_the_full_compact_row_to_host(cx: &mut TestAppContext) {
    let browser = open_with_style(cx, "compact");
    let tab = browser.new_tab(cx, "https://www.example.com/docs/page");
    browser.redraw(cx);
    browser.click(cx, tab_row_selector(&tab));
    assert_eq!(phase(&browser, cx), Some(Phase::InlineEdit));

    page_press(&browser, cx);
    assert_eq!(phase(&browser, cx), None);
    assert!(!panel_open(&browser, cx));
}

#[gpui::test]
fn compact_active_row_shows_the_url_then_renames_on_the_next_click(cx: &mut TestAppContext) {
    let browser = open_with_style(cx, "compact");
    let tab = browser.new_tab(cx, "https://www.example.com/docs/page");
    browser.redraw(cx);
    assert_eq!(browser.active(), tab);
    assert_eq!(phase(&browser, cx), None);

    browser.click(cx, tab_row_selector(&tab));
    assert_eq!(phase(&browser, cx), Some(Phase::InlineEdit));
    assert!(!panel_open(&browser, cx));

    browser.click(cx, tab_row_selector(&tab));
    assert_eq!(phase(&browser, cx), None);
    assert!(rename_open(&browser, cx));
    assert!(!panel_open(&browser, cx));

    browser.keys(cx, "escape");
    assert!(!rename_open(&browser, cx));
    assert!(!panel_open(&browser, cx));
}

#[gpui::test]
fn a_press_outside_the_full_compact_row_returns_it_to_host(cx: &mut TestAppContext) {
    let browser = open_with_style(cx, "compact");
    let tab = browser.new_tab(cx, "https://www.example.com/docs/page");
    browser.redraw(cx);
    browser.click(cx, tab_row_selector(&tab));
    assert_eq!(phase(&browser, cx), Some(Phase::InlineEdit));

    browser.click(cx, "toolbar-back");
    assert_eq!(phase(&browser, cx), None);
    assert!(!panel_open(&browser, cx));
}

fn open_top_strip_compact(cx: &mut TestAppContext) -> Browser {
    let browser = open_with_style(cx, "compact");
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("tabLayout", "top"),
            from_sync: false,
        },
    );
    browser
}

fn strip_tab_selector(tab: &TabId) -> &'static str {
    Box::leak(format!("strip-tab:{tab}").into_boxed_str())
}

fn strip_title_selector(tab: &TabId) -> &'static str {
    Box::leak(format!("strip-title:{tab}").into_boxed_str())
}

#[gpui::test]
fn compact_top_strip_chip_shows_the_url_then_renames_on_the_next_click(cx: &mut TestAppContext) {
    let browser = open_top_strip_compact(cx);
    let tab = browser.new_tab(cx, "https://www.example.com/docs/page");
    browser.redraw(cx);
    assert_eq!(browser.active(), tab);
    assert!(browser.bounds(cx, strip_title_selector(&tab)).is_some());
    assert_eq!(phase(&browser, cx), None);

    browser.click(cx, strip_tab_selector(&tab));
    assert_eq!(phase(&browser, cx), Some(Phase::InlineEdit));
    assert!(!panel_open(&browser, cx));

    browser.click(cx, strip_tab_selector(&tab));
    assert_eq!(phase(&browser, cx), None);
    assert!(rename_open(&browser, cx));
    assert!(!panel_open(&browser, cx));

    browser.keys(cx, "escape");
    assert!(!rename_open(&browser, cx));
    assert!(!panel_open(&browser, cx));
}

#[gpui::test]
fn a_press_outside_the_full_compact_chip_returns_it_to_host(cx: &mut TestAppContext) {
    let browser = open_top_strip_compact(cx);
    let tab = browser.new_tab(cx, "https://www.example.com/docs/page");
    browser.redraw(cx);
    browser.click(cx, strip_tab_selector(&tab));
    assert_eq!(phase(&browser, cx), Some(Phase::InlineEdit));

    browser.click(cx, "toolbar-back");
    assert_eq!(phase(&browser, cx), None);
    assert!(!panel_open(&browser, cx));
}

#[gpui::test]
fn picking_another_tab_returns_the_compact_row_to_host(cx: &mut TestAppContext) {
    let browser = open_with_style(cx, "compact");
    let first = browser.new_tab(cx, "https://www.example.com/a");
    let second = browser.new_tab(cx, "https://news.example.org/b");
    browser.redraw(cx);
    browser.click(cx, tab_row_selector(&first));
    browser.click(cx, tab_row_selector(&first));
    assert_eq!(phase(&browser, cx), Some(Phase::InlineEdit));

    browser.click(cx, tab_row_selector(&second));
    assert_eq!(browser.active(), second);
    assert_eq!(phase(&browser, cx), None);
}

#[gpui::test]
fn separate_style_never_enters_the_compact_states(cx: &mut TestAppContext) {
    let browser = open_with_style(cx, "separate");
    let tab = browser.new_tab(cx, "https://www.example.com/docs/page");
    browser.redraw(cx);
    browser.click(cx, tab_row_selector(&tab));
    browser.click(cx, tab_row_selector(&tab));
    assert_eq!(phase(&browser, cx), None);
    assert!(!panel_open(&browser, cx));
}

fn set_setting(browser: &Browser, cx: &mut TestAppContext, key: &str, value: &str) {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set(key, value),
            from_sync: false,
        },
    );
}

#[gpui::test]
fn compact_removes_the_toolbar_and_arc_address_fields(cx: &mut TestAppContext) {
    let browser = open_with_style(cx, "separate");
    browser.new_tab(cx, "https://www.example.com/docs/page");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "url-field").is_some());
    assert!(browser.bounds(cx, "arc-address").is_none());

    set_setting(&browser, cx, "tabAddressStyle", "compact");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "url-field").is_none());
    assert!(browser.bounds(cx, "arc-address").is_none());

    set_setting(&browser, cx, "addressBar", "sidebar");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "url-field").is_none());
    assert!(browser.bounds(cx, "arc-address").is_none());

    set_setting(&browser, cx, "tabAddressStyle", "separate");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "arc-address").is_some());
    assert!(browser.bounds(cx, "url-field").is_none());
}

#[gpui::test]
fn the_command_key_on_the_active_compact_row_enters_edit(cx: &mut TestAppContext) {
    let browser = open_with_style(cx, "compact");
    let tab = browser.new_tab(cx, "https://www.example.com/docs/page");
    browser.redraw(cx);
    assert_eq!(browser.active(), tab);
    browser.keys(cx, "cmd-l");
    assert_eq!(phase(&browser, cx), Some(Phase::Edit));
    assert!(panel_open(&browser, cx));
    browser.keys(cx, "escape");
    assert_eq!(phase(&browser, cx), None);
    assert!(!panel_open(&browser, cx));
}

#[gpui::test]
fn the_command_key_on_a_new_tab_page_keeps_the_centred_bar(cx: &mut TestAppContext) {
    let browser = open_with_style(cx, "compact");
    browser.new_tab(cx, "");
    browser.redraw(cx);
    browser.keys(cx, "cmd-l");
    assert_eq!(phase(&browser, cx), None);
}
