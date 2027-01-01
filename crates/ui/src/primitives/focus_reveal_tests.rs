use gpui::{
    Context, KeyDownEvent, Keystroke, Modifiers, ParentElement, Render, TestAppContext,
    VisualTestContext, deferred, div, prelude::*, px, size,
};

use super::*;
use crate::primitives::controls::focus_ring;
use crate::primitives::sheets::sheet_tab_back;
use crate::primitives::tokens::radius;

const LONGEST: i32 = 9;

fn span(start: i32, end: i32) -> Range<Pixels> {
    px(start as f32)..px(end as f32)
}

fn within(part: &Range<Pixels>, view: &Range<Pixels>) -> bool {
    part.start >= view.start && part.end <= view.end
}

fn moved(part: &Range<Pixels>, by: Pixels) -> Range<Pixels> {
    part.start + by..part.end + by
}

#[test]
fn every_reveal_stays_in_range_and_moves_only_as_far_as_it_must() {
    let mut cases = 0;
    for room in 0..=6 {
        for (top, bottom) in [(0, 0), (1, 0), (0, 1), (2, 1)] {
            let safe = span(top, room - bottom);
            for content in 0..=LONGEST {
                let max = (content - room).max(0);
                for offset in -max..=0 {
                    for start in 0..=content {
                        for end in start..=content {
                            cases += 1;
                            let part = span(start + offset, end + offset);
                            let from = px(offset as f32);
                            let limit = px(max as f32);
                            let next = revealed(from, limit, part.clone(), safe.clone());
                            let case = (room, top, bottom, content, offset, start, end);
                            assert!(next >= -limit && next <= Pixels::ZERO, "{case:?}");
                            let landed = moved(&part, next - from);
                            assert_eq!(
                                revealed(next, limit, landed.clone(), safe.clone()),
                                next,
                                "a second reveal moves nothing: {case:?}"
                            );
                            if within(&part, &safe) || safe.end <= safe.start {
                                assert_eq!(next, from, "{case:?}");
                                continue;
                            }
                            let nearest = (-max..=0)
                                .map(|to| px(to as f32))
                                .filter(|to| within(&moved(&part, *to - from), &safe))
                                .min_by_key(|to| (*to - from).abs());
                            match nearest {
                                Some(nearest) => assert_eq!(next, nearest, "{case:?}"),
                                None => assert!(
                                    next == -limit
                                        || next == Pixels::ZERO
                                        || landed.start == safe.start,
                                    "{case:?}"
                                ),
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(cases > 20_000, "{cases}");
}

#[test]
fn an_offset_left_past_the_end_is_only_touched_by_a_reveal() {
    let view = span(0, 100);
    assert_eq!(
        revealed(px(30.), px(50.), span(40, 60), view.clone()),
        px(30.)
    );
    assert_eq!(revealed(px(30.), px(50.), span(110, 130), view), px(0.));
}

#[test]
fn rounding_noise_never_scrolls() {
    let view = span(0, 100);
    let part = px(60.)..px(100.4);
    assert_eq!(revealed(px(-10.), px(50.), part, view), px(-10.));
}

struct Stops {
    outer: ScrollHandle,
    inner: ScrollHandle,
    root: FocusHandle,
    rows: Vec<FocusHandle>,
    popup: FocusHandle,
    last: FocusHandle,
}

fn stop(name: &'static str, index: usize, focus: &FocusHandle, window: &Window) -> Stateful<Div> {
    div()
        .id((name, index))
        .debug_selector(move || format!("{name}-{index}"))
        .relative()
        .flex_none()
        .h(px(40.))
        .track_focus(focus)
        .when(focus.is_focused(window), |this| {
            this.child(focus_ring(gpui::black(), radius::control(), true))
        })
}

fn gap() -> Div {
    div().flex_none().h(px(300.))
}

impl Render for Stops {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let inner = div()
            .id("inner")
            .flex_none()
            .h(px(100.))
            .flex()
            .flex_col()
            .overflow_y_scroll();
        let inner = follows_tab(inner, &self.inner, Pixels::ZERO, Pixels::ZERO).children(
            self.rows
                .iter()
                .enumerate()
                .map(|(index, focus)| stop("row", index, focus, window)),
        );
        let outer = div()
            .id("outer")
            .w(px(200.))
            .h(px(150.))
            .flex()
            .flex_col()
            .overflow_y_scroll();
        div()
            .size_full()
            .track_focus(&self.root)
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                if let Some(back) = sheet_tab_back(&event.keystroke) {
                    tab(None, back, window, cx);
                }
            })
            .child(
                follows_tab(outer, &self.outer, Pixels::ZERO, Pixels::ZERO)
                    .child(gap())
                    .child(inner)
                    .child(gap())
                    .child(deferred(stop("popup", 0, &self.popup, window)))
                    .child(stop("last", 0, &self.last, window))
                    .child(gap()),
            )
    }
}

struct Opened {
    outer: ScrollHandle,
    inner: ScrollHandle,
    rows: Vec<FocusHandle>,
    popup: FocusHandle,
    last: FocusHandle,
}

fn open(cx: &mut TestAppContext) -> (Opened, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let root = cx.focus_handle();
        window.focus(&root, cx);
        let stop = || cx.focus_handle().tab_stop(true);
        Stops {
            outer: ScrollHandle::new(),
            inner: ScrollHandle::new(),
            root,
            rows: (0..6).map(|_| stop()).collect(),
            popup: stop(),
            last: stop(),
        }
    });
    cx.simulate_resize(size(px(600.), px(900.)));
    cx.run_until_parked();
    let opened = view.read_with(cx, |view, _| Opened {
        outer: view.outer.clone(),
        inner: view.inner.clone(),
        rows: view.rows.clone(),
        popup: view.popup.clone(),
        last: view.last.clone(),
    });
    (opened, cx)
}

fn hold(cx: &mut VisualTestContext, key: &'static str, is_held: bool) {
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(key).expect("a key"),
        is_held,
        prefer_character_input: false,
    });
    cx.run_until_parked();
}

fn assert_ring_inside(cx: &mut VisualTestContext, views: &[&ScrollHandle]) {
    let ring = cx.debug_bounds("focus-ring").expect("a focus ring");
    for view in views {
        let view = view.bounds();
        assert!(
            ring.top() >= view.top() - SLOP && ring.bottom() <= view.bottom() + SLOP,
            "{ring:?} is outside {view:?}"
        );
    }
}

#[gpui::test]
fn a_held_tab_reveals_each_stop_through_both_scrollers_and_back(cx: &mut TestAppContext) {
    let (stops, cx) = open(cx);
    for (press, row) in stops.rows.iter().enumerate() {
        hold(cx, "tab", press > 0);
        cx.update(|window, _| assert!(row.is_focused(window)));
        assert_ring_inside(cx, &[&stops.inner, &stops.outer]);
    }
    for row in stops.rows.iter().rev().skip(1) {
        hold(cx, "shift-tab", true);
        cx.update(|window, _| assert!(row.is_focused(window)));
        assert_ring_inside(cx, &[&stops.inner, &stops.outer]);
    }
    let settled = (stops.outer.offset(), stops.inner.offset());
    hold(cx, "tab", false);
    assert_eq!(
        (stops.outer.offset(), stops.inner.offset()),
        settled,
        "the second row was already in view"
    );
}

#[gpui::test]
fn a_popup_over_a_scroller_never_scrolls_it(cx: &mut TestAppContext) {
    let (stops, cx) = open(cx);
    hold(cx, "tab", false);
    let before = stops.outer.offset();
    hold(cx, "shift-tab", false);
    cx.update(|window, _| assert!(stops.popup.is_focused(window)));
    let ring = cx.debug_bounds("focus-ring").expect("a focus ring");
    assert!(ring.top() > stops.outer.bounds().bottom());
    assert_eq!(stops.outer.offset(), before);
    hold(cx, "shift-tab", false);
    cx.update(|window, _| assert!(stops.last.is_focused(window)));
    assert_ne!(stops.outer.offset(), before);
    assert_ring_inside(cx, &[&stops.outer]);
}

#[gpui::test]
fn pointer_and_programmatic_focus_never_scroll(cx: &mut TestAppContext) {
    let (stops, cx) = open(cx);
    hold(cx, "tab", false);
    stops.inner.set_offset(point(px(0.), px(-20.)));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let before = (stops.outer.offset(), stops.inner.offset());
    let cut = cx.debug_bounds("row-0").expect("the first row");
    assert!(cut.top() < stops.inner.bounds().top());
    cx.update(|window, cx| window.blur(cx));
    cx.simulate_click(
        point(cut.center().x, cut.bottom() - px(5.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    cx.update(|window, _| assert!(stops.rows[0].is_focused(window)));
    assert!(cx.debug_bounds("focus-ring").is_some());
    assert_eq!((stops.outer.offset(), stops.inner.offset()), before);
    cx.update(|window, cx| window.focus(&stops.rows[5], cx));
    cx.run_until_parked();
    assert_eq!((stops.outer.offset(), stops.inner.offset()), before);
}

#[gpui::test]
fn a_view_scrolled_by_hand_is_measured_where_it_is_now(cx: &mut TestAppContext) {
    let (stops, cx) = open(cx);
    hold(cx, "tab", false);
    for offset in [0., -40., -400., -700.] {
        stops.outer.set_offset(point(px(0.), px(offset)));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        hold(cx, "tab", false);
        assert_ring_inside(cx, &[&stops.inner, &stops.outer]);
    }
}

#[gpui::test]
fn tab_that_wraps_to_the_same_control_brings_it_back(cx: &mut TestAppContext) {
    let (stops, cx) = open(cx);
    hold(cx, "tab", false);
    for back in [false, true] {
        stops.outer.set_offset(point(px(0.), px(0.)));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let ring = cx.debug_bounds("focus-ring").expect("a focus ring");
        assert!(ring.top() > stops.outer.bounds().bottom());
        cx.update(|window, cx| tab(Some(&stops.rows[0]), back, window, cx));
        cx.run_until_parked();
        cx.update(|window, _| assert!(stops.rows[0].is_focused(window)));
        assert_ring_inside(cx, &[&stops.inner, &stops.outer]);
    }
}
