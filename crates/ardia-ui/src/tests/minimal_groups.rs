use ardia_state::groups::GroupColor;
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, GroupPatch};
use ardia_theme::layout::sidebar;
use gpui::TestAppContext;

use super::nested_fold::{Active, Nested, nested, set_folded};
use super::support::{SteppedClock, tab_row};
use crate::scale::px;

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

#[gpui::test]
fn minimalism_draws_branches_and_the_standard_sidebar_keeps_its_folder_and_chevron(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Outer);
    let browser = &nested.browser;
    assert!(browser.bounds(cx, "group-dot").is_some());
    assert!(browser.bounds(cx, "group-branches").is_some());
    set_minimal(&nested, cx, false);
    for part in ["group-dot", "group-ring", "group-branches", "group-count"] {
        assert!(browser.bounds(cx, part).is_none(), "{part}");
    }
}

#[gpui::test]
fn a_closed_group_shows_a_ring_and_its_count_and_no_branches(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let nested = minimal(cx, Active::Outside);
    let browser = &nested.browser;
    assert!(browser.bounds(cx, "group-count").is_none());
    set_folded(browser, cx, &nested.outer, true);
    settle(&nested, cx);
    assert!(browser.bounds(cx, "group-ring").is_some());
    assert!(browser.bounds(cx, "group-count").is_some());
    assert!(browser.bounds(cx, "group-dot").is_none());
    browser.click(cx, "group-header");
    settle(&nested, cx);
    assert!(!browser.state().groups[&nested.outer].collapsed);
    assert!(browser.bounds(cx, "group-dot").is_some());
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
    let branches = browser.bounds(cx, "group-branches").expect("a branch");
    assert!(branches.top() <= row.top() && branches.bottom() >= row.bottom());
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
fn a_custom_icon_stands_in_for_the_dot(cx: &mut TestAppContext) {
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
    assert!(browser.bounds(cx, "group-dot").is_none());
    assert!(browser.bounds(cx, "group-branches").is_some());
}
