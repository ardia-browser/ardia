use std::time::Duration;

use gpui::{Modifiers, Pixels, Point, TestAppContext, point, px};

use super::sidebar_peek_holds::hide_sidebar;
use super::support::{Browser, peeking};
use super::usage_sharing::{Sharing, sharing_on};
use crate::sidebar::motion_clock;
use crate::window::motion::{Motion, PEEK_MOVE};

fn move_to(browser: &Browser, cx: &mut TestAppContext, at: Point<Pixels>) {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn edge_counts(sharing: &Sharing) -> Vec<(String, u64)> {
    sharing
        .taken()
        .into_iter()
        .filter_map(|(field, value)| {
            let step = field.strip_prefix("sidebar_edge_")?;
            step.ends_with("_command_bar")
                .then(|| (step.to_owned(), value.as_u64().unwrap_or(0)))
        })
        .collect()
}

fn counted(steps: &[&str]) -> Vec<(String, u64)> {
    let mut steps: Vec<(String, u64)> = steps.iter().map(|step| ((*step).to_owned(), 1)).collect();
    steps.sort();
    steps
}

#[gpui::test]
fn each_step_at_a_hidden_sidebars_edge_counts_once_on_each_side_of_the_command_bar(
    cx: &mut TestAppContext,
) {
    let sharing = sharing_on("edge-counts-steps");
    let browser = Browser::open(cx);
    let page = browser.drawn(cx, "page").center();
    hide_sidebar(&browser, cx);
    move_to(&browser, cx, page);
    assert_eq!(edge_counts(&sharing), counted(&[]));

    let near = point(px(10.), page.y);
    move_to(&browser, cx, near);
    move_to(&browser, cx, page);
    move_to(&browser, cx, near);
    assert_eq!(
        edge_counts(&sharing),
        counted(&["reached_before_command_bar"])
    );

    browser.keys(cx, "cmd-l");
    browser.redraw(cx);
    browser.keys(cx, "escape");
    browser.redraw(cx);
    move_to(&browser, cx, page);
    move_to(&browser, cx, near);
    move_to(&browser, cx, point(px(1.), page.y));
    assert!(peeking(&browser));
    assert_eq!(
        edge_counts(&sharing),
        counted(&["heard_after_command_bar", "reached_after_command_bar"])
    );
}

#[gpui::test]
fn a_hover_the_strip_already_believed_in_is_counted(cx: &mut TestAppContext) {
    let sharing = sharing_on("edge-counts-believed");
    let browser = Browser::open(cx);
    let edge = point(px(1.), browser.drawn(cx, "page").center().y);
    hide_sidebar(&browser, cx);
    browser.update(cx, |view, _, cx| {
        view.sidebar_edge.peek.strip_over = true;
        cx.notify();
    });
    browser.redraw(cx);
    move_to(&browser, cx, edge);
    assert!(!peeking(&browser));
    assert_eq!(
        edge_counts(&sharing),
        counted(&[
            "believed_on_before_command_bar",
            "heard_before_command_bar",
            "reached_before_command_bar",
        ])
    );
}

#[gpui::test]
fn a_hover_a_page_holding_the_pointer_refused_is_counted(cx: &mut TestAppContext) {
    let sharing = sharing_on("edge-counts-held");
    let browser = Browser::open(cx);
    let page = browser.drawn(cx, "page").center();
    hide_sidebar(&browser, cx);
    browser.host.hold_pointer(browser.active());
    move_to(&browser, cx, page);
    move_to(&browser, cx, point(px(1.), page.y));
    assert!(!peeking(&browser));
    assert_eq!(
        edge_counts(&sharing),
        counted(&[
            "heard_before_command_bar",
            "page_held_before_command_bar",
            "reached_before_command_bar",
        ])
    );
}

#[gpui::test]
fn a_pointer_at_an_unwatched_edge_is_counted(cx: &mut TestAppContext) {
    let sharing = sharing_on("edge-counts-unwatched");
    let browser = Browser::open(cx);
    let page = browser.drawn(cx, "page").center();
    hide_sidebar(&browser, cx);
    motion_clock::step_by_hand();
    browser.update(cx, |view, _, cx| {
        view.float_morph = Motion::rest(1.0);
        view.float_morph.go(
            0.0,
            Duration::from_secs(60),
            PEEK_MOVE.1,
            motion_clock::now(),
        );
        cx.notify();
    });
    browser.redraw(cx);
    move_to(&browser, cx, page);
    move_to(&browser, cx, point(px(1.), page.y));
    assert_eq!(
        edge_counts(&sharing),
        counted(&["reached_before_command_bar", "unwatched_before_command_bar"])
    );
}
