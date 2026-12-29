use ardia_theme::layout::{SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH};
use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, point, px};

use super::support::{Browser, FRAME, SteppedClock};
use crate::sidebar::resize::{rubber_band, unstretch};

fn width(browser: &Browser, cx: &mut TestAppContext) -> f32 {
    f32::from(browser.drawn(cx, "sidebar").size.width)
}

fn saved(browser: &Browser) -> f32 {
    browser.state().settings.sidebar_width as f32
}

fn step(browser: &Browser, cx: &mut TestAppContext) {
    crate::sidebar::motion_clock::advance(FRAME);
    browser.redraw(cx);
}

fn press(browser: &Browser, cx: &mut TestAppContext) -> Point<Pixels> {
    let at = browser.drawn(cx, "sidebar-resize").center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
    at
}

fn drag(browser: &Browser, cx: &mut TestAppContext, from: Point<Pixels>, by: f32) -> Point<Pixels> {
    let to = from + point(px(by), px(0.0));
    let mut visual = browser.visual(cx);
    for at in [from + point(px(by / 2.0), px(0.0)), to] {
        visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    }
    visual.run_until_parked();
    browser.redraw(cx);
    to
}

fn release(browser: &Browser, cx: &mut TestAppContext, at: Point<Pixels>) {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn put_on(browser: &Browser, cx: &mut TestAppContext, side: &str) {
    browser.patch(
        cx,
        ardia_state::settings::SettingsPatch::new().set("sidebarSide", side),
    );
    browser.redraw(cx);
}

#[gpui::test]
fn letting_go_past_a_limit_springs_the_edge_back_to_it(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (side, by, limit) in [
        ("left", -120.0, SIDEBAR_MIN_WIDTH),
        ("right", 120.0, SIDEBAR_MIN_WIDTH),
        ("left", 400.0, SIDEBAR_MAX_WIDTH),
    ] {
        let browser = Browser::open(cx);
        browser.settle_rows(cx);
        put_on(&browser, cx, side);
        let from = press(&browser, cx);
        let to = drag(&browser, cx, from, by);
        let stretched = width(&browser, cx);
        assert!((stretched - limit).abs() > 10.0, "{side} {by}: {stretched}");

        release(&browser, cx, to);
        assert_eq!(saved(&browser), limit, "the limit is saved at once");
        assert!(
            (width(&browser, cx) - stretched).abs() < 1.0,
            "{side} {by}: the edge starts back from where it was let go"
        );
        step(&browser, cx);
        step(&browser, cx);
        let moving = width(&browser, cx);
        assert!(
            (moving - limit).abs() > 1.0 && (moving - stretched).abs() > 1.0,
            "{side} {by}: {moving} is on the way from {stretched} to {limit}"
        );
        for _ in 0..60 {
            step(&browser, cx);
        }
        assert_eq!(width(&browser, cx), limit);
    }
}

#[gpui::test]
fn a_second_grab_catches_the_edge_where_it_is(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (side, by) in [("left", -120.0), ("right", 120.0)] {
        for frames in 1..=12 {
            let browser = Browser::open(cx);
            browser.settle_rows(cx);
            put_on(&browser, cx, side);
            let from = press(&browser, cx);
            let to = drag(&browser, cx, from, by);
            release(&browser, cx, to);
            for _ in 0..frames {
                step(&browser, cx);
            }
            let caught = width(&browser, cx);
            let from = press(&browser, cx);
            step(&browser, cx);
            step(&browser, cx);
            assert!(
                (width(&browser, cx) - caught).abs() < 0.5,
                "{side}, frame {frames}: the press holds the edge"
            );
            let to = drag(&browser, cx, from, by.signum() * 20.0);
            let pulled = unstretch(caught, SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH) - 20.0;
            let expected = rubber_band(pulled, SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
            let dragged = width(&browser, cx);
            assert!(
                (dragged - expected).abs() < 0.5,
                "{side}, frame {frames}: a drag from {caught} went to {dragged}, not {expected}"
            );
            release(&browser, cx, to);
        }
    }
}

#[gpui::test]
fn the_edge_goes_straight_back_with_reduce_motion_and_stays_put_within_its_limits(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.settle_rows(cx);
    let from = press(&browser, cx);
    let to = drag(&browser, cx, from, 20.0);
    let dragged = width(&browser, cx);
    release(&browser, cx, to);
    assert_eq!(width(&browser, cx), dragged);
    step(&browser, cx);
    assert_eq!(width(&browser, cx), dragged);

    cx.update(|cx| cx.set_reduce_motion(true));
    let from = press(&browser, cx);
    let to = drag(&browser, cx, from, -140.0);
    assert!(width(&browser, cx) < SIDEBAR_MIN_WIDTH - 10.0);
    release(&browser, cx, to);
    assert_eq!(width(&browser, cx), SIDEBAR_MIN_WIDTH);
}

#[gpui::test]
fn a_width_set_while_the_edge_springs_back_shows_at_once(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.settle_rows(cx);
    let from = press(&browser, cx);
    let to = drag(&browser, cx, from, -120.0);
    release(&browser, cx, to);
    step(&browser, cx);
    browser.patch(
        cx,
        ardia_state::settings::SettingsPatch::new().set("sidebarWidth", 240.0),
    );
    browser.redraw(cx);
    assert_eq!(width(&browser, cx), 240.0);
    browser.patch(
        cx,
        ardia_state::settings::SettingsPatch::new()
            .set("sidebarWidth", f64::from(SIDEBAR_MIN_WIDTH)),
    );
    browser.redraw(cx);
    assert_eq!(
        width(&browser, cx),
        SIDEBAR_MIN_WIDTH,
        "going back to the limit doesn't bring the spring back"
    );
}

#[gpui::test]
fn a_click_on_the_springing_edge_saves_nothing_and_lets_it_go_on(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (side, by) in [("left", -120.0), ("right", 120.0)] {
        for frames in 1..=14 {
            let browser = Browser::open(cx);
            browser.settle_rows(cx);
            put_on(&browser, cx, side);
            let from = press(&browser, cx);
            let to = drag(&browser, cx, from, by);
            release(&browser, cx, to);
            for _ in 0..frames {
                step(&browser, cx);
            }
            let at = press(&browser, cx);
            release(&browser, cx, at);
            assert_eq!(saved(&browser), SIDEBAR_MIN_WIDTH, "{side}, frame {frames}");
            for _ in 0..60 {
                step(&browser, cx);
            }
            assert_eq!(
                width(&browser, cx),
                SIDEBAR_MIN_WIDTH,
                "{side}, frame {frames}"
            );
        }
    }
}

#[gpui::test]
fn turning_on_reduce_motion_ends_the_spring(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.settle_rows(cx);
    let from = press(&browser, cx);
    let to = drag(&browser, cx, from, -120.0);
    release(&browser, cx, to);
    step(&browser, cx);
    assert!(width(&browser, cx) < SIDEBAR_MIN_WIDTH - 1.0);
    cx.update(|cx| cx.set_reduce_motion(true));
    browser.redraw(cx);
    assert_eq!(width(&browser, cx), SIDEBAR_MIN_WIDTH);
}
