use gpui::TestAppContext;

use super::support::Browser;
use crate::msg::Msg;

fn titlebar_shown(browser: &Browser, cx: &mut TestAppContext) -> bool {
    cx.native_titlebar_visible(browser.handle.into())
}

fn hide_sidebar(browser: &Browser, cx: &mut TestAppContext) {
    browser.keys(cx, "cmd-s");
    browser
        .handle
        .update(cx, |view, _, _| view.dock.snap(0.0))
        .expect("open");
    browser.redraw(cx);
}

fn peek_sidebar(browser: &Browser, cx: &mut TestAppContext) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::EdgeHover(true), window, cx);
            view.handle(Msg::EdgeHover(false), window, cx);
            view.handle(Msg::EdgeHover(true), window, cx);
            view.peek.snap(1.0);
        })
        .expect("open");
    cx.run_until_parked();
    browser.redraw(cx);
}

fn toggle_full_screen(browser: &Browser, cx: &mut TestAppContext) {
    browser
        .handle
        .update(cx, |_, window, _| window.toggle_fullscreen())
        .expect("open");
    cx.run_until_parked();
    browser.redraw(cx);
}

#[gpui::test]
fn the_native_titlebar_follows_the_visible_window_buttons(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    assert!(
        titlebar_shown(&browser, cx),
        "a docked sidebar draws the window buttons"
    );

    hide_sidebar(&browser, cx);
    assert!(
        !titlebar_shown(&browser, cx),
        "buttons parked off the edge must not stay live behind a hidden sidebar"
    );

    peek_sidebar(&browser, cx);
    assert!(
        titlebar_shown(&browser, cx),
        "the peeking sidebar brings the window buttons back"
    );

    browser.keys(cx, "cmd-s");
    browser
        .handle
        .update(cx, |view, _, _| view.dock.snap(1.0))
        .expect("open");
    browser.redraw(cx);
    assert!(
        titlebar_shown(&browser, cx),
        "docking the sidebar keeps the window buttons"
    );
}

#[gpui::test]
fn full_screen_keeps_the_native_titlebar_even_with_the_sidebar_hidden(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    hide_sidebar(&browser, cx);
    assert!(!titlebar_shown(&browser, cx));

    toggle_full_screen(&browser, cx);
    assert!(
        titlebar_shown(&browser, cx),
        "full screen hands the titlebar to the system"
    );

    toggle_full_screen(&browser, cx);
    assert!(
        !titlebar_shown(&browser, cx),
        "leaving full screen hides it again behind the hidden sidebar"
    );
}
