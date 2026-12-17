use std::sync::Arc;

use gpui::TestAppContext;

use crate::tests::support::{Browser, setting};

fn page_with_bar(cx: &mut TestAppContext, settings: &[(&str, &str)]) -> Browser {
    let browser = Browser::open(cx);
    for (key, value) in settings {
        setting(&browser, cx, key, *value);
    }
    browser.new_tab(cx, "https://quiet.test/page");
    browser.redraw(cx);
    browser
}

fn sidebar_kept_across_cmd_l(browser: &Browser, cx: &mut TestAppContext) -> bool {
    let before = browser.view(cx, |view| view.sidebar_drawn().unwrap());
    browser.keys(cx, "cmd-l");
    browser.view(cx, |view| {
        assert!(view.panel().is_open());
        view.sidebar_drawn()
            .is_some_and(|drawn| Arc::ptr_eq(&before, &drawn))
    })
}

#[gpui::test]
fn opening_the_centred_bar_over_a_page_reuses_an_unchanged_sidebar(cx: &mut TestAppContext) {
    let browser = page_with_bar(cx, &[("commandBarPlacement", "centred")]);
    assert!(sidebar_kept_across_cmd_l(&browser, cx));
    assert!(browser.bounds(cx, "command-panel").is_some());
    browser.keys(cx, "escape");
    browser.view(cx, |view| assert!(!view.panel().is_open()));
}

#[gpui::test]
fn opening_the_toolbar_panel_over_a_page_reuses_an_unchanged_sidebar(cx: &mut TestAppContext) {
    let browser = page_with_bar(cx, &[]);
    assert!(sidebar_kept_across_cmd_l(&browser, cx));
    browser.view(cx, |view| {
        assert_eq!(view.panel().variant, crate::omnibox::frame::Variant::Panel);
    });
}

#[gpui::test]
fn opening_the_bar_from_the_sidebar_field_still_redraws_the_sidebar(cx: &mut TestAppContext) {
    let browser = page_with_bar(cx, &[("addressBar", "sidebar")]);
    assert!(!sidebar_kept_across_cmd_l(&browser, cx));
}
