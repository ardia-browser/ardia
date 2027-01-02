use std::time::Duration;

use gpui::{
    Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext,
    point, px,
};

use super::support::{Browser, SteppedClock, handle_of};
use crate::host_data::SidePanelView;
use crate::popovers::side_panel::{DEFAULT_WIDTH, HEADER};
use crate::sidebar::motion_clock;

fn open_panel(cx: &mut TestAppContext) -> (SteppedClock, Browser, Bounds<Pixels>, Pixels) {
    let clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.host.set_side_panel(
        browser.window.clone(),
        Some(SidePanelView {
            extension_id: "a".into(),
            title: "Alpha".into(),
            icon: None,
            view: Some(handle_of(0x6300)),
            opened: 1,
        }),
    );
    for _ in 0..4 {
        motion_clock::advance(Duration::from_millis(400));
        cx.executor().advance_clock(Duration::from_millis(400));
        browser.redraw(cx);
    }
    let card = browser.drawn(cx, "extension-side-panel");
    let gap = browser.view(cx, |view| {
        view.chrome_layout().expect("laid out").frame.split_gap
    });
    (clock, browser, card, crate::scale::px(gap))
}

fn saved_width(browser: &Browser) -> f64 {
    browser.state().settings.extension_side_panel_width
}

fn drag(browser: &Browser, cx: &mut TestAppContext, from: Point<Pixels>, by: &[f32]) {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(from, None, Modifiers::none());
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    let mut at = from;
    for x in by {
        at = point(from.x + px(*x), from.y);
        visual.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
    }
    visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn click(browser: &Browser, cx: &mut TestAppContext, at: Point<Pixels>, click_count: usize) {
    let mut visual = browser.visual(cx);
    visual.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count,
        first_mouse: false,
    });
    visual.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count,
    });
    visual.run_until_parked();
    browser.redraw(cx);
}

fn reset_width(browser: &Browser, cx: &mut TestAppContext, y: Pixels) {
    browser.patch(
        cx,
        state::settings::SettingsPatch::new()
            .set("extensionSidePanelWidth", f64::from(DEFAULT_WIDTH)),
    );
    browser.redraw(cx);
    assert!(browser.drawn(cx, "extension-side-panel").bottom() > y);
}

#[gpui::test]
fn the_gap_beside_a_side_panel_resizes_it_all_the_way_down(cx: &mut TestAppContext) {
    let (_clock, browser, card, gap) = open_panel(cx);
    let header = card.top() + px(HEADER / 2.0);
    for y in [header, card.center().y, card.bottom() - px(20.0)] {
        for x in [
            card.left() + px(2.0),
            card.left() - gap + px(1.0),
            card.left() - gap / 2.0,
        ] {
            let before = saved_width(&browser);
            drag(&browser, cx, point(x, y), &[-4.0, -60.0]);
            let grown = saved_width(&browser) - before;
            assert!(
                (grown - 60.0).abs() <= 5.0,
                "dragging 60 points from {x:?}, {y:?} widened the panel by {grown}"
            );
            drag(&browser, cx, point(x - px(grown as f32), y), &[4.0, 200.0]);
            assert!(saved_width(&browser) < before);
            reset_width(&browser, cx, y);
        }
    }
}

#[gpui::test]
fn grabbing_a_side_panels_edge_does_not_make_it_jump(cx: &mut TestAppContext) {
    let (_clock, browser, card, gap) = open_panel(cx);
    for x in [card.left() - gap + px(1.0), card.left() + px(2.0)] {
        drag(&browser, cx, point(x, card.center().y), &[-3.0, -6.0]);
        let grown = saved_width(&browser) - f64::from(DEFAULT_WIDTH);
        assert!(
            (2.0..=6.0).contains(&grown),
            "dragging 6 points from {x:?} widened the panel by {grown}"
        );
        reset_width(&browser, cx, card.center().y);
    }
}

#[gpui::test]
fn double_clicking_the_gap_resets_the_side_panel_width(cx: &mut TestAppContext) {
    let (_clock, browser, _card, gap) = open_panel(cx);
    browser.patch(
        cx,
        state::settings::SettingsPatch::new().set("extensionSidePanelWidth", 480.0),
    );
    browser.redraw(cx);
    let card = browser.drawn(cx, "extension-side-panel");
    let at = point(card.left() - gap / 2.0, card.center().y);
    click(&browser, cx, at, 1);
    click(&browser, cx, at, 2);
    assert_eq!(saved_width(&browser), f64::from(DEFAULT_WIDTH));
}

#[gpui::test]
fn the_side_panels_page_keeps_the_pointer_past_its_edge(cx: &mut TestAppContext) {
    let (_clock, browser, card, gap) = open_panel(cx);
    let y = card.center().y;
    let reached = |cx: &mut TestAppContext, x| {
        cx.hit_test_native_view(browser.handle.into(), point(x, y))
            .is_some()
    };
    assert!(!reached(cx, card.left() - gap / 2.0));
    assert!(!reached(cx, card.left() + px(2.0)));
    assert!(reached(cx, card.left() + px(5.0)));
}
