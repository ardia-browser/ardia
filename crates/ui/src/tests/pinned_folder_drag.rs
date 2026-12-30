use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px};
use state::model::{Orientation, TabPin};
use state::{Action, GroupId, SplitId, TabId};
use theme::layout::sidebar;

use super::support::{Browser, creep, order, pin_of, release, tab_row};
use crate::sidebar::drag::{DropSpot, with_drag};
use crate::sidebar::drag_motion::group_row_key;

fn at(order: &[TabId], tab: &TabId) -> usize {
    order
        .iter()
        .position(|t| t == tab)
        .unwrap_or_else(|| panic!("{tab:?} is listed in {order:?}"))
}

fn setup_tabs(
    cx: &mut TestAppContext,
    prefix: &str,
    count: usize,
    active: usize,
) -> (Browser, Vec<TabId>) {
    let browser = Browser::open(cx);
    let tabs = (0..count)
        .map(|i| browser.new_tab(cx, &format!("https://{prefix}{i}.test/")))
        .collect::<Vec<_>>();
    browser.activate_tab(cx, &tabs[active]);
    redraw_settle(&browser, cx);
    (browser, tabs)
}

fn redraw_settle(browser: &Browser, cx: &mut TestAppContext) {
    browser.redraw(cx);
    browser.settle_rows(cx);
}

fn make_group(
    browser: &Browser,
    cx: &mut TestAppContext,
    tabs: &[&TabId],
    name: &str,
    pinned: bool,
    collapsed: bool,
) -> GroupId {
    browser.group_tabs(
        cx,
        tabs.iter().map(|t| (*t).clone()).collect(),
        name,
        pinned,
    );
    let group = browser
        .state()
        .groups
        .values()
        .find(|g| g.name == name)
        .map(|g| g.id.clone())
        .expect("the created group");
    if collapsed {
        browser.update_group(
            cx,
            &group,
            state::actions::GroupPatch {
                collapsed: Some(true),
                ..Default::default()
            },
        );
    }
    redraw_settle(browser, cx);
    group
}

fn make_split(
    browser: &Browser,
    cx: &mut TestAppContext,
    a: &TabId,
    b: &TabId,
) -> (SplitId, &'static str) {
    browser.split_tabs(cx, vec![a.clone(), b.clone()], Orientation::Horizontal);
    redraw_settle(browser, cx);
    let id = browser
        .state()
        .split_of(a.as_str())
        .expect("a split")
        .id
        .clone();
    let sel = super::support::id_selector("split-row", id.as_str());
    (id, sel)
}

fn group_header_y(browser: &Browser, group: &GroupId, offset: f32) -> Point<Pixels> {
    let key = group_row_key(group);
    let (_, top, left, width) = crate::sidebar::list_motion::row_frames(browser.window.as_str())
        .into_iter()
        .find(|(id, ..)| *id == key)
        .unwrap_or_else(|| panic!("group {group:?} frame is recorded"));
    let y = top + (sidebar::GROUP_BORDER + offset) * crate::scale::current();
    point(Pixels::from(left + width / 2.0), Pixels::from(y))
}

fn header_center(browser: &Browser, group: &GroupId) -> Point<Pixels> {
    group_header_y(browser, group, sidebar::row_height() / 2.0)
}

fn header_top(browser: &Browser, group: &GroupId) -> Point<Pixels> {
    group_header_y(browser, group, 3.0)
}

fn header_bottom(browser: &Browser, group: &GroupId) -> Point<Pixels> {
    group_header_y(browser, group, sidebar::row_height() - 3.0)
}

fn finish_drag(
    browser: &Browser,
    cx: &mut TestAppContext,
    visual: &mut VisualTestContext,
    to: Point<Pixels>,
) -> Option<DropSpot> {
    for _ in 0..3 {
        visual.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        visual.run_until_parked();
    }
    let aimed = with_drag(browser.window.as_str(), |s| s.aim.spot.clone());
    release(visual, to);
    redraw_settle(browser, cx);
    aimed
}

fn drag_to(
    browser: &Browser,
    cx: &mut TestAppContext,
    from: Point<Pixels>,
    to: Point<Pixels>,
) -> Option<DropSpot> {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    let lift = from + point(px(0.), px(if to.y < from.y { -12. } else { 12. }));
    visual.simulate_mouse_move(lift, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    creep(&mut visual, lift, to);
    finish_drag(browser, cx, &mut visual, to)
}

fn drag_via(
    browser: &Browser,
    cx: &mut TestAppContext,
    from: Point<Pixels>,
    mid: Point<Pixels>,
    to: Point<Pixels>,
) -> Option<DropSpot> {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    let lift = from + point(px(0.), px(12.));
    visual.simulate_mouse_move(lift, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    creep(&mut visual, lift, mid);
    creep(&mut visual, mid, to);
    finish_drag(browser, cx, &mut visual, to)
}

fn drag_to_drawn_header_bottom(
    browser: &Browser,
    cx: &mut TestAppContext,
    from: Point<Pixels>,
    near: Point<Pixels>,
) -> Option<DropSpot> {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    let lift = from + point(px(0.), px(12.));
    visual.simulate_mouse_move(lift, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();
    creep(&mut visual, lift, near);
    for _ in 0..6 {
        visual.simulate_mouse_move(near, MouseButton::Left, Modifiers::none());
        visual.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    let drawn = visual
        .debug_bounds("group-header")
        .expect("the folder header while dragging");
    let to = point(near.x, drawn.bottom() - px(3.0 * crate::scale::current()));
    creep(&mut visual, near, to);
    finish_drag(browser, cx, &mut visual, to)
}

fn make_tile_folder(browser: &Browser, cx: &mut TestAppContext, urls: &[&str]) -> Vec<TabId> {
    let tabs: Vec<TabId> = urls.iter().map(|url| browser.new_tab(cx, url)).collect();
    for tab in &tabs {
        browser.set_pin(cx, tab, Some(TabPin::TILE));
    }
    browser.act(
        cx,
        Action::AddToTileFolder {
            tabs: tabs[1..].to_vec(),
            onto: tabs[0].clone(),
            before: None,
        },
    );
    redraw_settle(browser, cx);
    tabs
}

fn assert_pinned_ahead(
    browser: &Browser,
    folder: &GroupId,
    moved: &[&TabId],
    before: &TabId,
    aimed: &Option<DropSpot>,
    case: &str,
) {
    let state = browser.state();
    assert!(state.groups[folder].pinned, "{case}; aimed={aimed:?}");
    assert_eq!(
        state.groups[folder].parent_id, None,
        "{case}; aimed={aimed:?}"
    );
    let ord = order(browser);
    let anchor = at(&ord, before);
    assert!(
        moved.iter().all(|t| at(&ord, t) < anchor),
        "{case}: {ord:?}"
    );
}

fn assert_split_outside(
    browser: &Browser,
    a: &TabId,
    b: &TabId,
    split_id: &SplitId,
    folder: &GroupId,
    folder_tabs: &[TabId],
    aimed: &Option<DropSpot>,
    case: &str,
) {
    let state = browser.state();
    for tab in [a, b] {
        assert_eq!(
            state.split_of(tab.as_str()).map(|s| s.id.clone()),
            Some(split_id.clone()),
            "{case}; aimed={aimed:?}"
        );
        assert_eq!(pin_of(browser, tab), None);
        assert_eq!(state.group_of(tab.as_str()), None);
    }
    assert_eq!(state.groups[folder].tab_ids, folder_tabs);
}

fn assert_tile_members_outside(
    browser: &Browser,
    members: &[TabId],
    parent: Option<&GroupId>,
    folder: &GroupId,
    folder_tabs: &[TabId],
    aimed: &Option<DropSpot>,
    case: &str,
) {
    let state = browser.state();
    for tab in members {
        assert_eq!(pin_of(browser, tab), None, "{case}; aimed={aimed:?}");
        assert_eq!(
            state.group_of(tab.as_str()).map(|g| &g.id),
            parent,
            "{case}; aimed={aimed:?}"
        );
    }
    assert_eq!(state.groups[folder].tab_ids, folder_tabs);
}

#[gpui::test]
fn dragging_a_bottom_pinned_folder_to_top_edge_of_another_reorders_and_keeps_it_pinned(
    cx: &mut TestAppContext,
) {
    for (prefix, top_collapsed, bottom_collapsed, test_center_nest) in [
        ("pf", true, true, false),
        ("epf", true, false, false),
        ("exp", false, false, false),
        ("expc", false, true, true),
    ] {
        let (browser, t) = setup_tabs(cx, prefix, 6, 5);
        let top = make_group(&browser, cx, &[&t[0], &t[1]], "Top", true, top_collapsed);
        let bottom = make_group(
            &browser,
            cx,
            &[&t[2], &t[3]],
            "Bottom",
            true,
            bottom_collapsed,
        );
        let aimed = drag_to(
            &browser,
            cx,
            header_center(&browser, &bottom),
            header_top(&browser, &top),
        );
        assert_pinned_ahead(&browser, &bottom, &[&t[2], &t[3]], &t[0], &aimed, prefix);
        if test_center_nest {
            let aimed_nest = drag_to(
                &browser,
                cx,
                header_center(&browser, &bottom),
                header_center(&browser, &top),
            );
            assert_eq!(
                browser.state().groups[&bottom].parent_id,
                Some(top),
                "center of expanded header still nests; aimed={aimed_nest:?}"
            );
        }
    }
}

#[gpui::test]
fn dragging_a_pinned_folder_between_two_collapsed_pinned_folders_reorders_without_unpinning(
    cx: &mut TestAppContext,
) {
    let (browser, t) = setup_tabs(cx, "mid", 8, 7);
    let first = make_group(&browser, cx, &[&t[0], &t[1]], "First", true, true);
    let second = make_group(&browser, cx, &[&t[2], &t[3]], "Second", true, true);
    let third = make_group(&browser, cx, &[&t[4], &t[5]], "Third", true, true);

    let aimed = drag_to(
        &browser,
        cx,
        header_center(&browser, &third),
        header_top(&browser, &second),
    );
    assert_pinned_ahead(
        &browser,
        &third,
        &[&t[4], &t[5]],
        &t[2],
        &aimed,
        "third above second",
    );
    let ord = order(&browser);
    assert!(
        at(&ord, &t[1]) < at(&ord, &t[4]),
        "third lands after first: {ord:?}"
    );

    let aimed_down = drag_to(
        &browser,
        cx,
        header_center(&browser, &first),
        header_bottom(&browser, &third),
    );
    assert_pinned_ahead(
        &browser,
        &first,
        &[&t[0], &t[1]],
        &t[2],
        &aimed_down,
        "first between third and second",
    );
    let ord = order(&browser);
    assert!(
        at(&ord, &t[5]) < at(&ord, &t[0]),
        "first lands after third: {ord:?}"
    );
}

#[gpui::test]
fn dragging_a_bottom_pinned_folder_above_a_pinned_tab_keeps_it_pinned_first(
    cx: &mut TestAppContext,
) {
    let (browser, t) = setup_tabs(cx, "pt", 5, 4);
    browser.pin_tabs(cx, vec![t[0].clone()], Some(TabPin::Row));
    redraw_settle(&browser, cx);
    let folder = make_group(&browser, cx, &[&t[1], &t[2]], "Bottom", true, true);
    let row = tab_row(&browser, cx, &t[0]);
    let target = point(row.center().x, row.top() + px(3.));
    let aimed = drag_to(&browser, cx, header_center(&browser, &folder), target);
    assert_pinned_ahead(
        &browser,
        &folder,
        &[&t[1], &t[2]],
        &t[0],
        &aimed,
        "above pinned tab",
    );
    assert_eq!(pin_of(&browser, &t[0]), Some(TabPin::Row));
}

#[gpui::test]
fn dragging_a_tab_above_a_collapsed_pinned_folder_pins_it_before_the_folder(
    cx: &mut TestAppContext,
) {
    for (prefix, start_pinned, has_prev_folder) in [("tab", true, true), ("up", false, false)] {
        let (browser, t) = setup_tabs(
            cx,
            prefix,
            if has_prev_folder { 7 } else { 5 },
            if has_prev_folder { 6 } else { 4 },
        );
        if start_pinned {
            browser.pin_tabs(cx, vec![t[0].clone()], Some(TabPin::Row));
            redraw_settle(&browser, cx);
        }
        let target_folder = if has_prev_folder {
            make_group(&browser, cx, &[&t[1], &t[2]], "First", true, true);
            make_group(&browser, cx, &[&t[3], &t[4]], "Second", true, true)
        } else {
            make_group(&browser, cx, &[&t[0], &t[1]], "Pinned", true, true)
        };
        let moved = if start_pinned { &t[0] } else { &t[3] };
        let anchor = if has_prev_folder { &t[3] } else { &t[0] };
        let from = tab_row(&browser, cx, moved).center();
        let aimed = drag_to(&browser, cx, from, header_top(&browser, &target_folder));
        assert_eq!(
            pin_of(&browser, moved),
            Some(TabPin::Row),
            "{prefix}; aimed={aimed:?}"
        );
        assert_eq!(browser.state().group_of(moved.as_str()), None);
        let ord = order(&browser);
        assert!(at(&ord, moved) < at(&ord, anchor), "{prefix}: {ord:?}");
        if has_prev_folder {
            assert!(at(&ord, &t[2]) < at(&ord, moved), "{prefix}: {ord:?}");
        }
    }
}

#[gpui::test]
fn dragging_a_nested_pinned_folder_above_a_collapsed_sibling_keeps_it_pinned_in_parent(
    cx: &mut TestAppContext,
) {
    let (browser, t) = setup_tabs(cx, "nest", 7, 6);
    let outer = make_group(
        &browser,
        cx,
        &[&t[0], &t[1], &t[2], &t[3], &t[4]],
        "Outer",
        true,
        false,
    );
    let inner_a = make_group(&browser, cx, &[&t[0], &t[1]], "InnerA", true, true);
    let inner_b = make_group(&browser, cx, &[&t[2], &t[3]], "InnerB", true, true);
    assert_eq!(
        browser.state().groups[&inner_a].parent_id,
        Some(outer.clone())
    );
    assert_eq!(
        browser.state().groups[&inner_b].parent_id,
        Some(outer.clone())
    );
    let aimed = drag_to(
        &browser,
        cx,
        header_center(&browser, &inner_b),
        header_top(&browser, &inner_a),
    );
    let state = browser.state();
    assert!(
        state.groups[&inner_b].pinned,
        "nested folder stays pinned; aimed={aimed:?}"
    );
    assert_eq!(state.groups[&inner_b].parent_id, Some(outer));
    let ord = order(&browser);
    assert!(
        at(&ord, &t[2]) < at(&ord, &t[0])
            && at(&ord, &t[3]) < at(&ord, &t[0])
            && at(&ord, &t[1]) < at(&ord, &t[4]),
        "{ord:?}"
    );
}

#[gpui::test]
fn dragging_a_pinned_split_row_above_a_collapsed_pinned_folder_keeps_it_pinned(
    cx: &mut TestAppContext,
) {
    let (browser, t) = setup_tabs(cx, "sp", 6, 5);
    let folder = make_group(&browser, cx, &[&t[0], &t[1]], "Pinned", true, true);
    browser.pin_tabs(cx, vec![t[2].clone(), t[3].clone()], Some(TabPin::Row));
    let (_, split_sel) = make_split(&browser, cx, &t[2], &t[3]);
    let from = browser.drawn(cx, split_sel).center();
    let aimed = drag_to(&browser, cx, from, header_top(&browser, &folder));
    for tab in [&t[2], &t[3]] {
        assert_eq!(pin_of(&browser, tab), Some(TabPin::Row), "aimed={aimed:?}");
    }
    let ord = order(&browser);
    assert!(
        at(&ord, &t[2]) < at(&ord, &t[0]) && at(&ord, &t[3]) < at(&ord, &t[0]),
        "{ord:?}"
    );
}

#[gpui::test]
fn dragging_a_folder_into_and_out_of_the_pinned_section_across_collapsed_folders_works(
    cx: &mut TestAppContext,
) {
    let (browser, t) = setup_tabs(cx, "io", 8, 7);
    let pinned_folder = make_group(&browser, cx, &[&t[0], &t[1]], "Pinned", true, true);
    let listed_first = make_group(&browser, cx, &[&t[2], &t[3]], "ListedA", false, true);
    let listed_second = make_group(&browser, cx, &[&t[4], &t[5]], "ListedB", false, true);
    let aimed_in = drag_to(
        &browser,
        cx,
        header_center(&browser, &listed_second),
        header_top(&browser, &pinned_folder),
    );
    assert!(
        browser.state().groups[&listed_second].pinned,
        "aimed={aimed_in:?}"
    );
    assert!(at(&order(&browser), &t[4]) < at(&order(&browser), &t[0]));
    let aimed_out = drag_to(
        &browser,
        cx,
        header_center(&browser, &listed_second),
        header_top(&browser, &listed_first),
    );
    assert!(
        !browser.state().groups[&listed_second].pinned,
        "aimed={aimed_out:?}"
    );
    let ord = order(&browser);
    assert!(
        at(&ord, &t[1]) < at(&ord, &t[4]) && at(&ord, &t[5]) < at(&ord, &t[2]),
        "{ord:?}"
    );
}

#[gpui::test]
fn dragging_a_tile_folder_around_collapsed_folders_leaves_its_tabs_outside(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let initial = browser.active();
    let members = make_tile_folder(&browser, cx, &["https://tf0.test/", "https://tf1.test/"]);
    let t: Vec<TabId> = (0..3)
        .map(|i| browser.new_tab(cx, &format!("https://tfl{i}.test/")))
        .collect();
    browser.activate_tab(cx, &t[2]);
    redraw_settle(&browser, cx);
    let folder = make_group(&browser, cx, &[&initial, &t[0]], "Collapsed", false, true);
    let from = browser.drawn(cx, "folder-tile").center();
    let aimed = drag_to(&browser, cx, from, header_center(&browser, &folder));
    assert_eq!(aimed, Some(DropSpot::BeforeRow(group_row_key(&folder))));
    assert_tile_members_outside(
        &browser,
        &members,
        None,
        &folder,
        &[initial.clone(), t[0].clone()],
        &aimed,
        "unpinned",
    );
    let ord = order(&browser);
    assert!(
        at(&ord, &members[0]) < at(&ord, &initial) && at(&ord, &members[1]) < at(&ord, &initial),
        "{ord:?}"
    );

    let browser = Browser::open(cx);
    let members = make_tile_folder(&browser, cx, &["https://ntf0.test/", "https://ntf1.test/"]);
    let t: Vec<TabId> = (0..5)
        .map(|i| browser.new_tab(cx, &format!("https://ntfl{i}.test/")))
        .collect();
    browser.activate_tab(cx, &t[4]);
    redraw_settle(&browser, cx);
    let outer = make_group(&browser, cx, &[&t[0], &t[1], &t[2]], "Outer", false, false);
    let inner = make_group(&browser, cx, &[&t[0], &t[1]], "Inner", false, true);
    let from = browser.drawn(cx, "folder-tile").center();
    let aimed = drag_to(&browser, cx, from, header_bottom(&browser, &inner));
    assert_eq!(aimed, Some(DropSpot::BeforeRow(group_row_key(&inner))));
    assert_tile_members_outside(
        &browser,
        &members,
        Some(&outer),
        &inner,
        &[t[0].clone(), t[1].clone()],
        &aimed,
        "nested",
    );
    let ord = order(&browser);
    assert!(
        at(&ord, &members[0]) < at(&ord, &t[0]) && at(&ord, &members[1]) < at(&ord, &t[0]),
        "{ord:?}"
    );
}

#[gpui::test]
fn dragging_an_unpinned_split_row_beside_a_collapsed_unpinned_folder_keeps_the_split_outside(
    cx: &mut TestAppContext,
) {
    let (browser, t) = setup_tabs(cx, "usp", 6, 5);
    let folder = make_group(&browser, cx, &[&t[0], &t[1]], "Collapsed", false, true);
    let (split_id, split_sel) = make_split(&browser, cx, &t[2], &t[3]);
    let from = browser.drawn(cx, split_sel).center();
    let aimed_above = drag_to(&browser, cx, from, header_top(&browser, &folder));
    assert_split_outside(
        &browser,
        &t[2],
        &t[3],
        &split_id,
        &folder,
        &[t[0].clone(), t[1].clone()],
        &aimed_above,
        "above",
    );
    let ord = order(&browser);
    assert!(
        at(&ord, &t[2]) < at(&ord, &t[0]) && at(&ord, &t[3]) < at(&ord, &t[0]),
        "{ord:?}"
    );

    let from_below = browser.drawn(cx, split_sel).center();
    let aimed_below =
        drag_to_drawn_header_bottom(&browser, cx, from_below, header_bottom(&browser, &folder));
    assert_split_outside(
        &browser,
        &t[2],
        &t[3],
        &split_id,
        &folder,
        &[t[0].clone(), t[1].clone()],
        &aimed_below,
        "below",
    );
    let ord = order(&browser);
    assert!(
        at(&ord, &t[1]) < at(&ord, &t[2]) && at(&ord, &t[1]) < at(&ord, &t[3]),
        "{ord:?}"
    );
}

#[gpui::test]
fn dragging_a_tile_folder_to_lower_edge_of_collapsed_folder_with_active_tab_keeps_it_outside(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let initial = browser.active();
    let members = make_tile_folder(
        &browser,
        cx,
        &["https://actf0.test/", "https://actf1.test/"],
    );
    let t: Vec<TabId> = (0..3)
        .map(|i| browser.new_tab(cx, &format!("https://actl{i}.test/")))
        .collect();
    browser.activate_tab(cx, &initial);
    redraw_settle(&browser, cx);
    let folder = make_group(
        &browser,
        cx,
        &[&initial, &t[0]],
        "CollapsedActive",
        false,
        true,
    );
    assert!(
        browser
            .bounds(cx, super::support::tab_row_selector(&initial))
            .is_some()
    );
    let from = browser.drawn(cx, "folder-tile").center();
    let mid = tab_row(&browser, cx, &t[2]).center();
    let aimed = drag_via(&browser, cx, from, mid, header_bottom(&browser, &folder));
    assert_eq!(aimed, Some(DropSpot::AfterRow(group_row_key(&folder))));
    assert_tile_members_outside(
        &browser,
        &members,
        None,
        &folder,
        &[initial, t[0].clone()],
        &aimed,
        "lower edge",
    );
    let ord = order(&browser);
    assert!(
        at(&ord, &t[0]) < at(&ord, &members[0]) && at(&ord, &t[0]) < at(&ord, &members[1]),
        "{ord:?}"
    );
}

#[gpui::test]
fn dragging_first_nested_folder_to_expanded_parent_top_edge_places_it_above_parent(
    cx: &mut TestAppContext,
) {
    let (browser, t) = setup_tabs(cx, "fnf", 5, 4);
    let outer = make_group(&browser, cx, &[&t[0], &t[1], &t[2]], "Outer", true, false);
    let inner = make_group(&browser, cx, &[&t[0], &t[1]], "Inner", true, true);
    assert_eq!(
        browser.state().groups[&inner].parent_id,
        Some(outer.clone())
    );
    let aimed = drag_to(
        &browser,
        cx,
        header_center(&browser, &inner),
        header_top(&browser, &outer),
    );
    assert_eq!(aimed, Some(DropSpot::BeforeRow(group_row_key(&outer))));
    let state = browser.state();
    assert!(state.groups[&inner].pinned);
    assert_eq!(state.groups[&inner].parent_id, None);
    assert_eq!(state.groups[&outer].tab_ids, vec![t[2].clone()]);
    let ord = order(&browser);
    assert!(
        at(&ord, &t[0]) < at(&ord, &t[2]) && at(&ord, &t[1]) < at(&ord, &t[2]),
        "{ord:?}"
    );
}

#[gpui::test]
fn dragging_first_split_in_expanded_folder_to_folder_top_edge_places_it_above_folder(
    cx: &mut TestAppContext,
) {
    let (browser, t) = setup_tabs(cx, "fsp", 5, 4);
    let folder = make_group(
        &browser,
        cx,
        &[&t[0], &t[1], &t[2]],
        "Expanded",
        false,
        false,
    );
    let (split_id, split_sel) = make_split(&browser, cx, &t[0], &t[1]);
    let from = browser.drawn(cx, split_sel).center();
    let aimed = drag_to(&browser, cx, from, header_top(&browser, &folder));
    assert_eq!(aimed, Some(DropSpot::BeforeRow(group_row_key(&folder))));
    assert_split_outside(
        &browser,
        &t[0],
        &t[1],
        &split_id,
        &folder,
        &[t[2].clone()],
        &aimed,
        "first split",
    );
    let ord = order(&browser);
    assert!(
        at(&ord, &t[0]) < at(&ord, &t[2]) && at(&ord, &t[1]) < at(&ord, &t[2]),
        "{ord:?}"
    );
}
