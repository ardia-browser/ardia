use gpui::TestAppContext;
use state::settings::{Settings, SettingsMeta, SettingsPatch};

use super::support::Browser;
use crate::settings::rows::{self, System};

fn open_with_reuse(cx: &mut TestAppContext, reuse: bool) -> Browser {
    let browser = Browser::open(cx);
    browser.patch(cx, SettingsPatch::new().set("reuseEmptyNewTab", reuse));
    browser.redraw(cx);
    browser
}

fn press_new_tab(browser: &Browser, cx: &mut TestAppContext) {
    browser.keys(cx, "cmd-t");
    browser.redraw(cx);
    assert!(browser.view(cx, |view| view.panel().is_hero()));
}

#[gpui::test]
fn new_tab_opens_one_tab_a_press_when_reuse_is_off(cx: &mut TestAppContext) {
    let browser = open_with_reuse(cx, false);
    let count = browser.tab_count();
    for pressed in 1..=3 {
        press_new_tab(&browser, cx);
        assert_eq!(browser.tab_count(), count + pressed);
    }
}

#[gpui::test]
fn new_tab_stays_on_the_empty_tab_when_reuse_is_on(cx: &mut TestAppContext) {
    let browser = open_with_reuse(cx, true);
    let page = browser.active();
    let count = browser.tab_count();
    press_new_tab(&browser, cx);
    let blank = browser.active();
    for _ in 0..3 {
        press_new_tab(&browser, cx);
        assert_eq!(browser.active(), blank);
        assert_eq!(browser.tab_count(), count + 1);
    }
    browser.activate_tab(cx, &page);
    press_new_tab(&browser, cx);
    assert_eq!(browser.active(), blank);
    assert_eq!(browser.tab_count(), count + 1);
}

#[gpui::test]
fn escape_after_repeated_presses_still_returns_to_the_page(cx: &mut TestAppContext) {
    let browser = open_with_reuse(cx, true);
    let page = browser.active();
    let count = browser.tab_count();
    press_new_tab(&browser, cx);
    press_new_tab(&browser, cx);
    browser.keys(cx, "escape");
    assert_eq!(browser.active(), page);
    assert_eq!(browser.tab_count(), count);
}

#[gpui::test]
fn a_repeated_press_keeps_the_typed_text(cx: &mut TestAppContext) {
    let browser = open_with_reuse(cx, true);
    press_new_tab(&browser, cx);
    browser.typed(cx, "birch");
    press_new_tab(&browser, cx);
    assert_eq!(
        browser.view(cx, |view| view.panel().typed().to_owned()),
        "birch"
    );
}

#[test]
fn the_toggle_shows_only_while_new_tab_opens_the_page() {
    let row = rows::find("tabs.reuseEmptyNewTab").expect("the row");
    let shown = |patch: SettingsPatch| {
        let mut settings = Settings::default();
        settings.apply(&mut SettingsMeta::default(), &patch, false, false);
        row.shown_in(&settings, &System::default())
    };
    assert!(shown(SettingsPatch::new().set("newTabOpens", "page")));
    assert!(!shown(
        SettingsPatch::new().set("newTabOpens", "commandBar")
    ));
    assert!(!shown(SettingsPatch::new().set("minimalismMode", true)));
}
