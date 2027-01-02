use std::time::Duration;

use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, point};
use state::groups::GroupColor;
use state::settings::SettingsPatch;
use state::{Action, GroupPatch};
use theme::layout::sidebar;

use super::nested_fold::{Active, Nested, nested, set_folded};
use super::support::{SteppedClock, hover, id_selector, release, tab_row};
use crate::scale::px;
use crate::sidebar::drag::live_spot;
use crate::sidebar::group_list::{BRANCH_ENDS, folder_art::FOLDER_TARGETS};
use crate::sidebar::list_motion::{offset, row_drawn_top};
use crate::sidebar::motion_clock::advance;

fn minimal(cx: &mut TestAppContext, active: Active) -> Nested {
    let nested = nested(cx, 12, active);
    for (group, color) in [
        (&nested.outer, GroupColor::Blue),
        (&nested.inner, GroupColor::Green),
    ] {
        nested.browser.update_group(
            cx,
            group,
            GroupPatch {
                color: Some(Some(color)),
                ..GroupPatch::default()
            },
        );
    }
    set_minimal(&nested, cx, true);
    nested
}

fn set_minimal(nested: &Nested, cx: &mut TestAppContext, on: bool) {
    nested
        .browser
        .patch(cx, SettingsPatch::new().set("minimalismMode", on));
    settle(nested, cx);
}

fn settle(nested: &Nested, cx: &mut TestAppContext) {
    nested.browser.redraw(cx);
    nested.browser.settle_rows(cx);
    nested.browser.redraw(cx);
}

fn drawn_folder(nested: &Nested, cx: &mut TestAppContext, kind: &str) -> Option<f32> {
    FOLDER_TARGETS.take();
    nested.browser.redraw(cx);
    FOLDER_TARGETS.with_borrow(|drawn| {
        drawn
            .iter()
            .find(|(key, _)| key.contains(kind) && key.contains(nested.outer.as_str()))
            .map(|(_, open)| *open)
    })
}

fn point_at_header(nested: &Nested, cx: &mut TestAppContext) {
    let first = tab_row(&nested.browser, cx, &nested.tabs[1]);
    let header = first.center() - point(px(0.0), px(sidebar::row_pitch()));
    hover(&mut nested.browser.visual(cx), header);
    for _ in 0..20 {
        advance(Duration::from_millis(16));
        nested.browser.redraw(cx);
    }
}

#[gpui::test]
fn minimalism_draws_branches_and_the_standard_sidebar_keeps_its_folder_and_chevron(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Outer);
    let browser = &nested.browser;
    let chevron = id_selector("group-chevron", nested.outer.as_str());
    point_at_header(&nested, cx);
    assert!(browser.bounds(cx, "group-close").is_some(), "hovered");
    assert!(browser.bounds(cx, chevron).is_none());
    assert_eq!(drawn_folder(&nested, cx, "group-outline"), Some(1.0));
    assert_eq!(drawn_folder(&nested, cx, "group-folder"), None);
    assert!(browser.bounds(cx, "group-branches").is_some());
    set_minimal(&nested, cx, false);
    point_at_header(&nested, cx);
    assert_eq!(drawn_folder(&nested, cx, "group-outline"), None);
    assert_eq!(drawn_folder(&nested, cx, "group-folder"), Some(1.0));
    assert!(browser.bounds(cx, chevron).is_some());
    for part in ["group-branches", "group-count"] {
        assert!(browser.bounds(cx, part).is_none(), "{part}");
    }
}

#[gpui::test]
fn a_closed_group_shows_a_closed_folder_and_its_count_and_no_branches(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Outside);
    let browser = &nested.browser;
    assert!(browser.bounds(cx, "group-count").is_none());
    set_folded(browser, cx, &nested.outer, true);
    settle(&nested, cx);
    assert_eq!(drawn_folder(&nested, cx, "group-outline"), Some(0.0));
    assert!(browser.bounds(cx, "group-count").is_some());
    assert!(browser.bounds(cx, "group-branches").is_none());
    browser.click(cx, "group-header");
    settle(&nested, cx);
    assert!(!browser.state().groups[&nested.outer].collapsed);
    assert_eq!(drawn_folder(&nested, cx, "group-outline"), Some(1.0));
}

#[gpui::test]
fn a_closed_group_keeps_a_branch_to_the_tab_it_still_shows(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Inner);
    let browser = &nested.browser;
    set_folded(browser, cx, &nested.outer, true);
    settle(&nested, cx);
    let active = browser.active();
    let row = tab_row(browser, cx, &active);
    let ends = painted_ends(&nested, cx);
    assert!(!ends.is_empty(), "the branch is painted");
    for end in ends {
        assert!(
            (end - row.center().y).abs() <= px(1.0),
            "a branch ends at {end:?}, its row is centered at {:?}",
            row.center().y
        );
    }
}

#[gpui::test]
fn members_sit_right_of_the_trunk_and_nested_groups_step_in_once_more(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Outer);
    let browser = &nested.browser;
    let step = px(sidebar::ROW_CONTENT_LEFT + 14.0 / 2.0 + sidebar::BRANCH_INDENT);
    let outside = tab_row(browser, cx, &nested.tabs[0]);
    let outer = tab_row(browser, cx, &nested.tabs[1]);
    let inner = tab_row(browser, cx, &nested.tabs[2]);
    assert_eq!(outer.left() - outside.left(), step);
    assert_eq!(inner.left() - outer.left(), step);
}

#[gpui::test]
fn a_custom_icon_stands_in_for_the_folder(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Outside);
    let browser = &nested.browser;
    for group in [&nested.outer, &nested.inner] {
        browser.act(
            cx,
            Action::UpdateGroup {
                group: group.clone(),
                patch: GroupPatch {
                    icon: Some(Some("🐜".into())),
                    ..GroupPatch::default()
                },
            },
        );
    }
    settle(&nested, cx);
    assert_eq!(drawn_folder(&nested, cx, "group-outline"), None);
    assert!(browser.bounds(cx, "favicon-emoji:🐜").is_some());
    assert!(browser.bounds(cx, "group-branches").is_some());
}

#[gpui::test]
fn a_nested_tab_never_loses_its_branch_while_the_outer_group_folds(cx: &mut TestAppContext) {
    assert_a_folding_group_keeps_the_branch(cx, false);
}

#[gpui::test]
fn a_tab_two_groups_down_never_loses_its_branch_either(cx: &mut TestAppContext) {
    assert_a_folding_group_keeps_the_branch(cx, true);
}

fn assert_a_folding_group_keeps_the_branch(cx: &mut TestAppContext, deeper: bool) {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Inner);
    let active = nested.browser.active();
    if deeper {
        let rows = nested.tabs[4..6].to_vec();
        nested.browser.group_tabs(cx, rows, "Deep", false);
        let state = nested.browser.state();
        let deep = state.group_of(active.as_str()).expect("a group");
        assert_eq!(
            state.groups[&deep.id].parent_id.as_ref(),
            Some(&nested.inner)
        );
        settle(&nested, cx);
    }
    let mut partly = 0;
    for collapsed in [true, false] {
        set_folded(&nested.browser, cx, &nested.outer, collapsed);
        for frame in 0..24 {
            let ends = painted_branches(&nested, cx);
            let center = tab_row(&nested.browser, cx, &active).center().y;
            let meeting: Vec<f32> = ends
                .iter()
                .filter(|(end, _)| (*end - center).abs() <= px(1.0))
                .map(|(_, opacity)| *opacity)
                .collect();
            let shown: f32 = meeting.iter().sum();
            assert!(
                (shown - 1.0).abs() < 0.02,
                "closing {collapsed}, frame {frame}: {meeting:?} of {ends:?} at {center:?}"
            );
            partly += usize::from(meeting.len() == 2);
            advance(Duration::from_millis(10));
        }
        settle(&nested, cx);
    }
    assert!(partly > 4, "both groups drew it while it moved: {partly}");
}

fn painted_branches(nested: &Nested, cx: &mut TestAppContext) -> Vec<(Pixels, f32)> {
    BRANCH_ENDS.take();
    nested.browser.redraw(cx);
    BRANCH_ENDS.take()
}

fn painted_ends(nested: &Nested, cx: &mut TestAppContext) -> Vec<Pixels> {
    let painted = painted_branches(nested, cx);
    painted.into_iter().map(|(end, _)| end).collect()
}

fn center(nested: &Nested, cx: &mut TestAppContext, row: usize) -> Point<Pixels> {
    tab_row(&nested.browser, cx, &nested.tabs[row]).center()
}

fn assert_ends_at(nested: &Nested, cx: &mut TestAppContext, rows: &[usize], headers: usize) {
    let ends = painted_ends(nested, cx);
    assert_eq!(ends.len(), rows.len() + headers, "one for each: {ends:?}");
    assert_ends_meet(nested, cx, rows, &ends);
}

fn assert_ends_meet(nested: &Nested, cx: &mut TestAppContext, rows: &[usize], ends: &[Pixels]) {
    for row in rows {
        let center = center(nested, cx, *row).y;
        assert!(
            ends.iter().any(|end| (*end - center).abs() <= px(1.0)),
            "no branch meets row {row} at {center:?}: {ends:?}"
        );
    }
}

fn assert_branches_follow_a_drag(
    cx: &mut TestAppContext,
    grab: impl Fn(&Nested, &mut TestAppContext) -> Point<Pixels>,
    over: usize,
    left: &[usize],
    headers: usize,
) -> Pixels {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Outside);
    assert_ends_at(&nested, cx, &(1..10).collect::<Vec<_>>(), 1);
    let before = center(&nested, cx, 9).y;
    let from = grab(&nested, cx);
    let target = tab_row(&nested.browser, cx, &nested.tabs[over]);
    let to = point(target.center().x, target.top() - px(1.0));
    let mut visual = nested.browser.visual(cx);
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for at in [from + point(px(0.0), px(12.0)), (from + to) / 2.0, to, to] {
        visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        visual.run_until_parked();
    }
    for _ in 0..12 {
        advance(Duration::from_millis(40));
        assert_ends_at(&nested, cx, left, headers);
    }
    assert!(
        live_spot(nested.browser.window.as_str()).is_some(),
        "the drag has a place to land"
    );
    let moved = center(&nested, cx, 9).y - before;
    release(&mut visual, to);
    for _ in 0..40 {
        let ends = painted_ends(&nested, cx);
        assert_ends_meet(&nested, cx, left, &ends);
        advance(Duration::from_millis(10));
    }
    nested.browser.settle_rows(cx);
    let state = nested.browser.state();
    let rows: Vec<usize> = (0..nested.tabs.len())
        .filter(|row| state.group_of(nested.tabs[*row].as_str()).is_some())
        .collect();
    let still_nested = state.groups[&nested.inner].parent_id.is_some();
    assert_ends_at(&nested, cx, &rows, usize::from(still_nested));
    moved
}

#[gpui::test]
fn branches_stay_on_rows_that_slide_to_a_new_place(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Outside);
    let window = nested.browser.window.clone();
    let rest = center(&nested, cx, 8).y;
    nested.browser.act(
        cx,
        Action::MoveTab {
            tab: nested.tabs[9].clone(),
            window: window.clone(),
            index: 6,
        },
    );
    let mut slid = false;
    for _ in 0..20 {
        assert_ends_at(&nested, cx, &(1..10).collect::<Vec<_>>(), 1);
        let drawn = || row_drawn_top(window.as_str(), &nested.tabs[8]);
        let painted = drawn();
        slid |= offset(window.as_str(), &nested.tabs[8]).is_some_and(|y| y.abs() > 1.0);
        advance(Duration::from_millis(10));
        assert_eq!(drawn(), painted, "a row stays where it was last drawn");
    }
    assert!(slid, "the row slides");
    assert!(center(&nested, cx, 8).y - rest > px(20.0));
}

#[gpui::test]
fn branches_follow_rows_pushed_down_by_a_tab_held_between_them(cx: &mut TestAppContext) {
    let grab = |nested: &Nested, cx: &mut TestAppContext| center(nested, cx, 10);
    let rows: Vec<usize> = (1..10).collect();
    let moved = assert_branches_follow_a_drag(cx, grab, 8, &rows, 1);
    assert!(moved > px(20.0), "a gap opened: {moved:?}");
}

#[gpui::test]
fn branches_follow_rows_below_a_gap_inside_a_nested_group(cx: &mut TestAppContext) {
    let grab = |nested: &Nested, cx: &mut TestAppContext| center(nested, cx, 10);
    let rows: Vec<usize> = (1..10).collect();
    let moved = assert_branches_follow_a_drag(cx, grab, 4, &rows, 1);
    assert!(moved > px(20.0), "a gap opened: {moved:?}");
}

#[gpui::test]
fn a_lifted_member_leaves_its_branch(cx: &mut TestAppContext) {
    let grab = |nested: &Nested, cx: &mut TestAppContext| center(nested, cx, 7);
    assert_branches_follow_a_drag(cx, grab, 9, &[1, 2, 3, 4, 5, 6, 8, 9], 1);
}

#[gpui::test]
fn a_lifted_nested_group_leaves_its_branch(cx: &mut TestAppContext) {
    let grab = |nested: &Nested, cx: &mut TestAppContext| {
        center(nested, cx, 2) - point(px(0.0), px(sidebar::row_pitch()))
    };
    assert_branches_follow_a_drag(cx, grab, 8, &[1, 6, 7, 8, 9], 0);
}
