use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px};

use super::drag_autohide::reveal_floating_sidebar;
use super::support::{Browser, SteppedClock};
use crate::msg::Msg;

fn grab_handle(browser: &Browser, cx: &mut TestAppContext) -> (VisualTestContext, Point<Pixels>) {
    let at = browser.drawn(cx, "sidebar-resize").center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    for step in 1..=2 {
        visual.simulate_mouse_move(
            at + point(px(20.0 * step as f32), px(0.0)),
            MouseButton::Left,
            Modifiers::none(),
        );
        visual.run_until_parked();
    }
    (visual, at + point(px(40.0), px(0.0)))
}

fn dragging(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.update(cx, |view, _, _| view.ui().sidebar_drag.is_some())
}

fn holds_peek(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.update(cx, |view, _, _| view.peek_holders().resize)
}

fn width(browser: &Browser) -> f64 {
    browser.state().settings.sidebar_width
}

fn release_on_new_handle(browser: &Browser, cx: &mut TestAppContext) {
    let at = browser.drawn(cx, "sidebar-resize").center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
}

#[gpui::test]
fn hiding_the_docked_sidebar_mid_drag_drops_the_width(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.settle_rows(cx);
    let before = width(&browser);
    let (mut visual, release) = grab_handle(&browser, cx);
    assert!(dragging(&browser, cx), "the drag started");

    browser.keys(cx, "cmd-s");
    browser.update(cx, |view, _, _| view.snap_dock(0.0));
    browser.redraw(cx);
    assert!(!dragging(&browser, cx), "the drag ended with its handle");
    assert!(!holds_peek(&browser, cx));
    visual.simulate_mouse_up(release, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(width(&browser), before);

    browser.keys(cx, "cmd-s");
    browser.update(cx, |view, _, _| view.snap_dock(1.0));
    browser.redraw(cx);
    release_on_new_handle(&browser, cx);
    assert!(!dragging(&browser, cx));
    assert_eq!(width(&browser), before);
}

#[gpui::test]
fn closing_the_floating_peek_mid_drag_drops_the_width(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    cx.update(|cx| cx.set_reduce_motion(true));
    let browser = Browser::open(cx);
    reveal_floating_sidebar(&browser, cx);
    let before = width(&browser);
    let (mut visual, release) = grab_handle(&browser, cx);
    assert!(dragging(&browser, cx), "the drag started");

    browser.update(cx, |view, window, cx| {
        view.handle(Msg::EdgeHover(false), window, cx);
        view.peek.snap(0.0);
    });
    browser.redraw(cx);
    assert!(!dragging(&browser, cx), "the drag ended with its handle");
    assert!(!holds_peek(&browser, cx));
    visual.simulate_mouse_up(release, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(width(&browser), before);

    browser.update(cx, |view, window, cx| {
        view.handle(Msg::EdgeHover(true), window, cx);
        view.peek.snap(1.0);
    });
    browser.redraw(cx);
    release_on_new_handle(&browser, cx);
    assert!(!dragging(&browser, cx));
    assert_eq!(width(&browser), before);
}
