use gpui::{Bounds, Modifiers, MouseButton, Pixels, Point, TestAppContext, point, px, size};

use super::support::{Browser, SteppedClock, id_selector, tab_selector, top_strip};
use crate::sidebar::dock_drag;

const CARRIED: &str = "carried-tab";

fn with_room(browser: &Browser, cx: &mut TestAppContext) {
    browser
        .handle
        .update(cx, |_, window, _| {
            window.simulate_popup_room(Some(Bounds::new(
                point(px(-2000.), px(-2000.)),
                size(px(6000.), px(6000.)),
            )));
        })
        .expect("the window is open");
}

fn off_center(tab: Bounds<Pixels>) -> Point<Pixels> {
    tab.origin + point(px(34.), px(10.))
}

enum Source {
    Tab,
    Dock,
    Selection,
    Pane(Point<Pixels>),
}

fn carry(
    browser: &Browser,
    cx: &mut TestAppContext,
    start: Point<Pixels>,
    stops: [Point<Pixels>; 2],
    source: Source,
) {
    let step = |cx: &mut TestAppContext, at: Point<Pixels>| {
        let mut visual = browser.visual(cx);
        visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        browser.redraw(cx);
    };
    browser
        .visual(cx)
        .simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    step(cx, start + point(px(12.), px(0.)));
    step(cx, start + point(px(24.), px(0.)));
    assert_eq!(
        browser.bounds(cx, CARRIED),
        None,
        "the strip or sidebar already draws the dragged tab"
    );
    if matches!(source, Source::Dock) {
        let x = start.x + px(dock_drag::DOCK_PITCH);
        let lift = px(ardia_theme::layout::tab_strip::CARD_TOP + dock_drag::DOCK_LIFT_SLOP);
        for y in [start.y, lift] {
            step(cx, point(x, y));
            assert!(dock_drag::ghost_hidden(browser.window.as_str()));
            assert_eq!(
                browser.bounds(cx, CARRIED),
                None,
                "pin still in the dock at {y:?}"
            );
        }
        let lifted = point(x, lift + px(1.));
        step(cx, lifted);
        assert!(browser.drawn(cx, CARRIED).contains(&lifted));
    }
    let grab = browser
        .handle
        .update(cx, |_, _, cx| cx.active_drag_cursor_offset())
        .expect("the window is open")
        .expect("the tab is being dragged");
    let grab = match source {
        Source::Pane(inset) => grab + inset,
        _ => grab,
    };
    for stop in stops {
        step(cx, stop);
        let drawn = browser.drawn(cx, CARRIED);
        assert_eq!(
            browser.bounds(cx, "drag-ghost-count").is_some(),
            matches!(source, Source::Selection),
            "the preview shows a count only for multiple tabs at {stop:?}"
        );
        assert!(
            drawn.contains(&stop),
            "the tab is under the pointer at {stop:?}, not at {drawn:?}"
        );
        assert_eq!(
            stop - drawn.origin,
            grab,
            "the preview keeps its grab point"
        );
    }
    step(cx, start);
    assert_eq!(browser.bounds(cx, CARRIED), None);
    step(cx, stops[0]);
    browser.drawn(cx, CARRIED);
    browser
        .visual(cx)
        .simulate_mouse_up(stops[0], MouseButton::Left, Modifiers::none());
    browser.redraw(cx);
    assert_eq!(
        browser.bounds(cx, CARRIED),
        None,
        "a drop puts the tab away"
    );
}

fn outside(browser: &Browser, cx: &mut TestAppContext) -> [Point<Pixels>; 2] {
    let viewport = browser
        .handle
        .update(cx, |_, window, _| window.viewport_size())
        .expect("the window is open");
    [
        point(viewport.width + px(300.), px(200.)),
        point(px(-250.), viewport.height + px(150.)),
    ]
}

#[gpui::test]
fn a_sidebar_tab_stays_visible_when_it_is_dragged_out_of_its_window(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://stays.test/");
    let tab = browser.new_tab(cx, "https://carried.test/");
    browser.settle_rows(cx);
    with_room(&browser, cx);
    let row = browser.drawn(cx, tab_selector("tab-row", &tab));
    let stops = outside(&browser, cx);
    carry(&browser, cx, off_center(row), stops, Source::Tab);
}

fn page_and_outside(browser: &Browser, cx: &mut TestAppContext) -> [Point<Pixels>; 2] {
    let page = browser
        .handle
        .update(cx, |_, window, _| {
            Bounds::new(Point::default(), window.viewport_size()).center()
        })
        .expect("the window is open");
    [page, outside(browser, cx)[0]]
}

#[gpui::test]
fn reordering_a_pin_or_tab_in_the_revealed_strip_keeps_one_preview(cx: &mut TestAppContext) {
    use crate::sidebar::{motion_clock, tab_strip};
    use ardia_state::{model::TabPin, settings::SettingsPatch};

    let _clock = SteppedClock::start();
    for pinned in [true, false] {
        let browser = top_strip(cx);
        browser.host.enable_page_slots();
        let first = browser.new_tab(cx, "https://first.test/");
        let second = browser.new_tab(cx, "https://second.test/");
        let (kind, source) = if pinned {
            browser.pin_tabs(cx, vec![first.clone(), second], Some(TabPin::TILE));
            ("strip-pin", Source::Dock)
        } else {
            ("strip-tab", Source::Tab)
        };
        browser.patch(cx, SettingsPatch::new().set("autoHideTabs", true));
        browser.update(cx, |view, _, _| view.snap_dock(0.0));
        browser.redraw(cx);
        with_room(&browser, cx);
        browser
            .visual(cx)
            .simulate_mouse_move(point(px(240.), px(2.)), None, Modifiers::none());
        motion_clock::advance(tab_strip::PEEK_IN);
        browser.redraw(cx);
        let start = browser.drawn(cx, tab_selector(kind, &first)).center();
        let stops = page_and_outside(&browser, cx);
        carry(&browser, cx, start, stops, source);
        tab_strip::reset_peek(&browser.window);
    }
}

#[gpui::test]
fn a_split_pane_keeps_its_grab_point_in_the_expanded_row(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.host.enable_page_slots();
    let first = browser.new_tab(cx, "https://first.test/");
    let second = browser.new_tab(cx, "https://second.test/");
    browser.split_tabs(
        cx,
        vec![first, second.clone()],
        ardia_state::model::Orientation::Horizontal,
    );
    browser.settle_rows(cx);
    with_room(&browser, cx);
    let state = browser.state();
    let split = state.split_of(second.as_str()).expect("a split");
    let row = browser.drawn(cx, id_selector("split-row", split.id.as_str()));
    let pane = browser.drawn(cx, tab_selector("split-pane", &second));
    let source = Source::Pane(pane.origin - row.origin);
    let stops = page_and_outside(&browser, cx);
    carry(&browser, cx, pane.center(), stops, source);
}

#[gpui::test]
fn the_selected_tab_count_follows_the_drag_over_the_page_and_outside(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.host.enable_page_slots();
    browser.new_tab(cx, "https://stays.test/");
    let first = browser.new_tab(cx, "https://first.test/");
    let second = browser.new_tab(cx, "https://second.test/");
    browser.select_tabs(cx, vec![first.clone(), second]);
    browser.settle_rows(cx);
    with_room(&browser, cx);
    let from = browser.drawn(cx, tab_selector("tab-row", &first));
    let stops = page_and_outside(&browser, cx);
    carry(&browser, cx, off_center(from), stops, Source::Selection);
}

#[gpui::test]
fn a_strip_tab_stays_visible_when_it_is_dragged_out_of_its_window(cx: &mut TestAppContext) {
    let browser = top_strip(cx);
    browser.new_tab(cx, "https://stays.test/");
    let tab = browser.new_tab(cx, "https://carried.test/");
    browser.rest_strip(cx);
    with_room(&browser, cx);
    let chip = browser.drawn(cx, tab_selector("strip-tab", &tab));
    let stops = outside(&browser, cx);
    carry(&browser, cx, off_center(chip), stops, Source::Tab);
}

#[gpui::test]
fn a_strip_tab_grabbed_near_the_bottom_stays_under_the_pointer_in_minimalism(
    cx: &mut TestAppContext,
) {
    let browser = top_strip(cx);
    browser.patch(
        cx,
        ardia_state::settings::SettingsPatch::new().set("minimalismMode", true),
    );
    browser.new_tab(cx, "https://stays.test/");
    let tab = browser.new_tab(cx, "https://carried.test/");
    browser.rest_strip(cx);
    with_room(&browser, cx);
    let chip = browser.drawn(cx, tab_selector("strip-tab", &tab));
    let bottom = chip.center().y + px(ardia_theme::layout::tab_strip::ITEM_HEIGHT / 2.);
    let start = point(chip.center().x, bottom - px(1.));
    let stops = outside(&browser, cx);
    carry(&browser, cx, start, stops, Source::Tab);
}

#[gpui::test]
fn a_tab_dragged_over_a_page_that_covers_the_window_is_drawn_above_it(cx: &mut TestAppContext) {
    for (covers, strip) in [(true, false), (true, true), (false, false)] {
        let browser = if strip {
            top_strip(cx)
        } else {
            Browser::open(cx)
        };
        if covers {
            browser.host.enable_page_slots();
        }
        browser.new_tab(cx, "https://stays.test/");
        let tab = browser.new_tab(cx, "https://carried.test/");
        browser.settle_rows(cx);
        browser.rest_strip(cx);
        with_room(&browser, cx);
        let kind = if strip { "strip-tab" } else { "tab-row" };
        let start = browser.drawn(cx, tab_selector(kind, &tab)).center();
        let viewport = browser
            .handle
            .update(cx, |_, window, _| window.viewport_size())
            .expect("the window is open");
        let page = point(viewport.width * 0.6, viewport.height * 0.5);
        let edge = point(viewport.width - px(24.), viewport.height * 0.5);
        browser
            .visual(cx)
            .simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
        let mut step = |at: Point<Pixels>| {
            browser
                .visual(cx)
                .simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
            browser.redraw(cx);
            browser.bounds(cx, CARRIED).is_some_and(|b| b.contains(&at))
        };
        step(start + point(px(12.), px(0.)));
        let frame = point(viewport.width - px(2.), viewport.height * 0.5);
        for at in [page, edge, frame, edge] {
            assert_eq!(
                step(at),
                covers,
                "only a page above the window needs the tab drawn above it, here at {at:?}"
            );
        }
        step(edge);
        let hover = crate::sidebar::drag::with_drag(browser.window.as_str(), |s| s.page_hover);
        assert!(strip || hover.is_target(), "the edge offers a split");
        step(page);
        browser
            .visual(cx)
            .simulate_mouse_up(page, MouseButton::Left, Modifiers::none());
        browser.redraw(cx);
        assert_eq!(browser.bounds(cx, CARRIED), None);
    }
}
