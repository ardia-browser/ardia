use ardia_state::model::TabLayout;
use ardia_state::{Action, GroupId, GroupPatch, TabId};
use gpui::{Bounds, Pixels, TestAppContext};

use super::support::{Browser, key};
use crate::sidebar::motion_clock;

const FRAME: std::time::Duration = std::time::Duration::from_micros(8_333);

fn settle(browser: &Browser, cx: &mut TestAppContext) {
    if !motion_clock::stepped() {
        motion_clock::step_by_hand();
    }
    for _ in 0..60 {
        motion_clock::advance(FRAME);
        browser.redraw(cx);
    }
}

fn fold(browser: &Browser, cx: &mut TestAppContext, group: &GroupId, collapsed: bool) {
    browser.act(
        cx,
        Action::UpdateGroup {
            group: group.clone(),
            patch: GroupPatch {
                collapsed: Some(collapsed),
                ..GroupPatch::default()
            },
        },
    );
    settle(browser, cx);
}

fn right(b: Bounds<Pixels>) -> f32 {
    f32::from(b.origin.x) + f32::from(b.size.width)
}

fn in_view(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> Result<(), String> {
    let chip = browser
        .bounds(cx, key("strip-tab", tab.as_str()))
        .ok_or("the selected tab is drawn")?;
    let clip = browser
        .bounds(cx, "tab-strip-clip")
        .ok_or("the strip is drawn")?;
    let end = browser
        .bounds(cx, "strip-new-tab")
        .map(|b| f32::from(b.origin.x))
        .filter(|x| *x < right(clip))
        .unwrap_or(right(clip));
    let (left, right_edge) = (f32::from(chip.origin.x), right(chip));
    if left + 0.5 < f32::from(clip.origin.x) || right_edge > end + 0.5 {
        return Err(format!(
            "the selected tab spans {left}..{right_edge}, the strip shows {}..{end}",
            f32::from(clip.origin.x)
        ));
    }
    Ok(())
}

fn crowded(cx: &mut TestAppContext, nested: bool) -> (Browser, Vec<TabId>, GroupId) {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::SetTabLayout {
            window: Some(browser.window.clone()),
            layout: TabLayout::Top,
        },
    );
    let tabs: Vec<TabId> = (0..40)
        .map(|i| browser.new_tab(cx, &format!("https://crowd{i}.test/")))
        .collect();
    browser.act(
        cx,
        Action::GroupTabs {
            tabs: tabs[..8].to_vec(),
            name: "Work".into(),
            pinned: false,
        },
    );
    let work = browser
        .state()
        .groups
        .values()
        .find(|g| g.name == "Work")
        .map(|g| g.id.clone())
        .expect("the group");
    if nested {
        browser.act(
            cx,
            Action::GroupTabs {
                tabs: tabs[2..5].to_vec(),
                name: "Inner".into(),
                pinned: false,
            },
        );
    }
    fold(&browser, cx, &work, true);
    browser.act(
        cx,
        Action::ActivateTab {
            tab: tabs[39].clone(),
        },
    );
    settle(&browser, cx);
    (browser, tabs, work)
}

#[gpui::test]
fn opening_and_closing_a_group_keeps_the_selected_tab_in_view_on_a_crowded_top_strip(
    cx: &mut TestAppContext,
) {
    for nested in [false, true] {
        let (browser, tabs, work) = crowded(cx, nested);
        let active = &tabs[39];
        in_view(&browser, cx, active).unwrap_or_else(|e| panic!("nested={nested} before: {e}"));
        fold(&browser, cx, &work, false);
        in_view(&browser, cx, active)
            .unwrap_or_else(|e| panic!("nested={nested} after the group opens: {e}"));
        fold(&browser, cx, &work, true);
        in_view(&browser, cx, active)
            .unwrap_or_else(|e| panic!("nested={nested} after the group closes: {e}"));
    }
}

#[gpui::test]
fn opening_a_wide_group_reveals_the_selected_member_not_the_group_start(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::SetTabLayout {
            window: Some(browser.window.clone()),
            layout: TabLayout::Top,
        },
    );
    let tabs: Vec<TabId> = (0..40)
        .map(|i| browser.new_tab(cx, &format!("https://wide{i}.test/")))
        .collect();
    browser.act(
        cx,
        Action::GroupTabs {
            tabs: tabs[10..34].to_vec(),
            name: "Wide".into(),
            pinned: false,
        },
    );
    let wide = browser
        .state()
        .groups
        .values()
        .find(|g| g.name == "Wide")
        .map(|g| g.id.clone())
        .expect("the group");
    fold(&browser, cx, &wide, true);
    browser.act(
        cx,
        Action::ActivateTab {
            tab: tabs[33].clone(),
        },
    );
    settle(&browser, cx);
    fold(&browser, cx, &wide, false);
    in_view(&browser, cx, &tabs[33]).unwrap_or_else(|e| panic!("after the wide group opens: {e}"));
}

#[gpui::test]
fn auto_hidden_top_strip_reveals_above_toolbar_and_sidebar_location_moves_tabs(
    cx: &mut TestAppContext,
) {
    use ardia_state::model::SidebarSide;
    use ardia_state::settings::SettingsPatch;
    use gpui::{AppContext as _, Modifiers, VisualTestContext, point, px};
    use std::time::Instant;

    let browser = Browser::open(cx);
    let tab = browser.active();
    browser.host.set_native_views(
        tab,
        Some(ardia_engine::NativeViewHandle(
            0x4200_0200 as *mut std::ffi::c_void,
        )),
        None,
    );
    browser.act(
        cx,
        Action::SetTabLayout {
            window: Some(browser.window.clone()),
            layout: TabLayout::Top,
        },
    );
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("autoHideTabs", true)
                .set("pageFrameZeroWhenTabsHidden", true),
            from_sync: false,
        },
    );
    assert!(browser.bounds(cx, "strip-peek-edge").is_some());
    assert!(browser.bounds(cx, "strip-peek").is_none());
    let toolbar = browser.bounds(cx, "toolbar").expect("the toolbar");

    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(point(px(200.0), px(2.0)), None, Modifiers::none());
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.out,
            "hovering the top edge opens the auto-hidden strip"
        );
        peek.moved_at = Some(Instant::now() - crate::sidebar::tab_strip::PEEK_IN);
    });
    browser.redraw(cx);

    let peek = browser
        .bounds(cx, "strip-peek")
        .expect("the peeking top tab bar");
    let overlap = point(
        toolbar.origin.x + px(40.0),
        (peek.bottom().min(toolbar.bottom()) + peek.top().max(toolbar.top())) / 2.0,
    );
    cx.update_window(browser.handle.into(), |_, window, _| {
        let scene = window.rendered_scene().flatten_groups();
        let at = overlap.scale(window.scale_factor());
        let peek_scaled = peek.scale(window.scale_factor());
        let toolbar_scaled = toolbar.scale(window.scale_factor());
        let top_quad = scene
            .quads
            .iter()
            .filter(|q| q.bounds.contains(&at) && q.content_mask.bounds.contains(&at))
            .max_by_key(|q| q.order)
            .expect("a top quad at the overlap");
        let peek_bg_order = scene
            .quads
            .iter()
            .filter(|q| {
                q.bounds.contains(&at)
                    && q.content_mask.bounds.contains(&at)
                    && (q.bounds.origin.y - peek_scaled.origin.y).0.abs() <= 1.0
                    && (q.bounds.bottom() - peek_scaled.bottom()).0.abs() <= 1.0
                    && q.background
                        .as_solid()
                        .is_some_and(|color| color.is_opaque())
            })
            .map(|q| q.order)
            .max()
            .expect("an opaque strip-peek background quad");
        let toolbar_max_order = scene
            .quads
            .iter()
            .filter(|q| {
                q.bounds.contains(&at)
                    && q.content_mask.bounds.contains(&at)
                    && (q.bounds.origin.y - toolbar_scaled.origin.y).0.abs() <= 1.0
                    && (q.bounds.bottom() - toolbar_scaled.bottom()).0.abs() <= 1.0
            })
            .map(|q| q.order)
            .max()
            .unwrap_or(0);
        assert!(
            peek_bg_order > toolbar_max_order,
            "strip-peek background ({peek_bg_order}) must paint above toolbar ({toolbar_max_order})"
        );
        assert!(
            top_quad.order >= peek_bg_order,
            "the top quad at {at:?} should belong to strip-peek, not the toolbar"
        );
    })
    .expect("the window is open");
    let page = browser.bounds(cx, "page").expect("the page");
    let peek_only = point(peek.left() + px(40.0), peek.bottom() - px(1.0));
    assert!(
        peek_only.y >= toolbar.bottom() && peek_only.y >= page.top(),
        "the peeked strip {peek:?} reaches over the page {page:?} below the toolbar {toolbar:?}"
    );
    assert!(
        cx.hit_test_native_view(browser.handle.into(), peek_only)
            .is_none(),
        "the peeked strip keeps the page beneath it from taking the click"
    );
    crate::sidebar::tab_strip::reset_peek(&browser.window);
    VisualTestContext::from_window(browser.handle.into(), cx).simulate_mouse_move(
        point(px(400.0), px(300.0)),
        None,
        Modifiers::none(),
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "strip-peek").is_none());
    assert!(
        cx.hit_test_native_view(browser.handle.into(), peek_only)
            .is_some(),
        "with the strip closed the page takes the click there"
    );

    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new()
                .set("autoHideTabs", false)
                .set("tabLayout", TabLayout::Sidebar)
                .set("sidebarSide", SidebarSide::Right),
            from_sync: false,
        },
    );
    let state = browser.state();
    assert_eq!(
        state.tab_layout(browser.window.as_str()),
        TabLayout::Sidebar
    );
    assert_eq!(
        state.sidebar_side(browser.window.as_str()),
        SidebarSide::Right
    );
    assert!(browser.bounds(cx, "strip-peek").is_none());
}

fn auto_hidden_top_strip_with_open_peek(cx: &mut TestAppContext) -> Browser {
    use ardia_state::settings::SettingsPatch;
    use gpui::{Modifiers, VisualTestContext, point, px};

    let browser = Browser::open(cx);
    browser.act(
        cx,
        Action::SetTabLayout {
            window: Some(browser.window.clone()),
            layout: TabLayout::Top,
        },
    );
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("autoHideTabs", true),
            from_sync: false,
        },
    );
    VisualTestContext::from_window(browser.handle.into(), cx).simulate_mouse_move(
        point(px(200.0), px(2.0)),
        None,
        Modifiers::none(),
    );
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.out,
            "hovering the top edge opens the auto-hidden strip"
        );
        peek.moved_at = Some(std::time::Instant::now() - crate::sidebar::tab_strip::PEEK_IN);
    });
    browser.redraw(cx);
    assert!(browser.bounds(cx, "strip-peek").is_some());
    browser
}

#[gpui::test]
fn leaving_the_window_through_the_top_edge_starts_closing_the_peeked_strip(
    cx: &mut TestAppContext,
) {
    use gpui::{VisualTestContext, point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    VisualTestContext::from_window(browser.handle.into(), cx).simulate_event(
        gpui::MouseExitEvent {
            position: point(px(200.0), px(-4.0)),
            ..Default::default()
        },
    );
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.leave_at.is_some(),
            "leaving the window through the top edge starts the strip's close delay"
        );
        peek.leave_at =
            Some(std::time::Instant::now() - crate::sidebar::tab_strip::PEEK_CLOSE_DELAY);
    });
    browser.redraw(cx);
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(!peek.out, "the strip closes once the delay passes");
    });
}

#[gpui::test]
fn page_full_screen_closes_a_peeked_strip_instead_of_bringing_it_back(cx: &mut TestAppContext) {
    use ardia_state::PageUpdate;
    use gpui::{Modifiers, VisualTestContext, point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let tab = browser.active();
    let full = |on: bool| Action::UpdatePage {
        tab: tab.clone(),
        update: PageUpdate {
            fullscreen: Some(on),
            ..PageUpdate::default()
        },
    };
    browser.act(cx, full(true));
    browser.redraw(cx);
    assert!(browser.bounds(cx, "strip-peek").is_none());
    VisualTestContext::from_window(browser.handle.into(), cx).simulate_mouse_move(
        point(px(400.0), px(300.0)),
        None,
        Modifiers::none(),
    );
    browser.act(cx, full(false));
    browser.redraw(cx);
    assert!(
        browser.bounds(cx, "strip-peek").is_none(),
        "leaving page full screen brings back a strip the pointer is nowhere near"
    );
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| assert!(!peek.out));
}

fn exit_through_the_top(browser: &Browser, cx: &mut TestAppContext) {
    use gpui::{VisualTestContext, point, px};

    VisualTestContext::from_window(browser.handle.into(), cx).simulate_event(
        gpui::MouseExitEvent {
            position: point(px(200.0), px(-1.0)),
            ..Default::default()
        },
    );
}

fn elapse(cx: &mut TestAppContext, total: std::time::Duration) {
    let step = crate::sidebar::tab_strip::PEEK_REACH_POLL;
    let mut waited = std::time::Duration::ZERO;
    while waited < total {
        cx.executor().advance_clock(step);
        cx.run_until_parked();
        waited += step;
    }
}

fn peek_is(browser: &Browser, out: bool, closing: bool) -> bool {
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        peek.out == out && peek.leave_at.is_some() == closing
    })
}

#[gpui::test]
fn a_pointer_that_overshoots_the_top_edge_into_the_menu_bar_keeps_the_peeked_strip_open(
    cx: &mut TestAppContext,
) {
    use gpui::{point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    exit_through_the_top(&browser, cx);
    assert!(
        peek_is(&browser, true, false),
        "a pointer 10 points up in the menu bar is still on the strip's reach, so no close starts"
    );
    elapse(cx, crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 5);
    browser.redraw(cx);
    assert!(
        peek_is(&browser, true, false),
        "the strip stays open for as long as the pointer rests in the menu bar"
    );
    assert!(browser.bounds(cx, "strip-peek").is_some());
}

#[gpui::test]
fn the_peeked_strip_closes_once_the_pointer_leaves_the_menu_bar_reach(cx: &mut TestAppContext) {
    use gpui::{point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    exit_through_the_top(&browser, cx);
    elapse(cx, crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 2);
    assert!(peek_is(&browser, true, false));

    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-60.0))));
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, true),
        "a pointer past the reach starts the close delay"
    );
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        peek.tick(std::time::Instant::now() + crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 2);
        assert!(!peek.out, "the strip closes once the delay passes");
    });
}

#[gpui::test]
fn a_pointer_pushed_to_the_top_of_the_screen_over_a_notch_menu_bar_keeps_the_peeked_strip_open(
    cx: &mut TestAppContext,
) {
    use gpui::{point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    browser.host.set_menu_bar_height(px(37.0));
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-37.0))));
    exit_through_the_top(&browser, cx);
    assert!(
        peek_is(&browser, true, false),
        "a pointer against the top of the screen is inside a 37 point menu bar, so no close starts"
    );
    elapse(cx, crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 5);
    browser.redraw(cx);
    assert!(
        peek_is(&browser, true, false),
        "the strip stays open while the pointer rests against the top of the screen"
    );
    assert!(browser.bounds(cx, "strip-peek").is_some());

    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-38.0))));
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, true),
        "a pointer above the whole menu bar is past the reach"
    );
}

#[gpui::test]
fn a_menu_bar_shorter_than_the_reach_does_not_shrink_it(cx: &mut TestAppContext) {
    use gpui::{point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    browser.host.set_menu_bar_height(px(10.0));
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-20.0))));
    exit_through_the_top(&browser, cx);
    assert!(
        peek_is(&browser, true, false),
        "the reach never drops below its own height whatever the menu bar height is"
    );
}

#[gpui::test]
fn a_pointer_that_slides_sideways_out_of_the_menu_bar_reach_closes_the_peeked_strip(
    cx: &mut TestAppContext,
) {
    use gpui::{point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let width = browser
        .handle
        .update(cx, |_, window, _| window.viewport_size().width)
        .expect("open");
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    exit_through_the_top(&browser, cx);
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(peek_is(&browser, true, false));

    for sideways in [
        point(px(20.0), px(-10.0)),
        point(width + px(30.0), px(-10.0)),
    ] {
        browser.host.set_pointer_in_window(Some(sideways));
        elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
        assert!(
            peek_is(&browser, true, true),
            "a pointer above the traffic lights or past the right edge is off the strip's reach: {sideways:?}"
        );
        crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
            peek.leave_at = None;
        });
        browser
            .host
            .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
        exit_through_the_top(&browser, cx);
        elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    }
}

#[gpui::test]
fn a_pointer_that_returns_to_the_menu_bar_reach_while_the_strip_is_closing_keeps_it_open(
    cx: &mut TestAppContext,
) {
    use gpui::{point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    exit_through_the_top(&browser, cx);
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);

    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-60.0))));
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, true),
        "a pointer past the reach starts the close delay"
    );

    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, false),
        "a pointer back within the reach before the delay ends cancels the close"
    );
    elapse(cx, crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 3);
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        peek.tick(std::time::Instant::now() + crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 2);
        assert!(
            peek.out,
            "the strip stays open for a pointer that came back to the menu bar"
        );
    });
}

#[gpui::test]
fn a_close_is_committed_only_after_the_pointer_is_read_again(cx: &mut TestAppContext) {
    use gpui::{point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-60.0))));
    exit_through_the_top(&browser, cx);
    assert!(peek_is(&browser, true, true));

    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        peek.leave_at =
            Some(std::time::Instant::now() - crate::sidebar::tab_strip::PEEK_CLOSE_DELAY);
    });
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    browser.redraw(cx);
    assert!(
        peek_is(&browser, true, true),
        "a frame drawn between two reads of the pointer does not close the strip it has just returned to"
    );
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, false),
        "the next read of the pointer finds it back in the reach and cancels the close"
    );

    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-60.0))));
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        peek.leave_at =
            Some(std::time::Instant::now() - crate::sidebar::tab_strip::PEEK_CLOSE_DELAY);
    });
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, false, false),
        "a pointer still past the reach when the delay ends closes the strip"
    );
}

#[gpui::test]
fn the_menu_bar_reach_follows_the_window_when_it_is_resized_under_the_pointer(
    cx: &mut TestAppContext,
) {
    use gpui::{VisualTestContext, point, px, size};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let (width, height) = browser
        .handle
        .update(cx, |_, window, _| {
            let viewport = window.viewport_size();
            (viewport.width, viewport.height)
        })
        .expect("open");
    browser
        .host
        .set_pointer_in_window(Some(point(width - px(20.0), px(-10.0))));
    exit_through_the_top(&browser, cx);
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, false),
        "a pointer 10 points above the strip's right end is held"
    );

    VisualTestContext::from_window(browser.handle.into(), cx)
        .simulate_resize(size(width / 2.0, height));
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, true),
        "once the window is narrower than the pointer's x the pointer is past the strip's right end and the close starts"
    );
}

#[gpui::test]
fn a_pointer_that_comes_back_onto_the_strip_from_the_menu_bar_keeps_it_open(
    cx: &mut TestAppContext,
) {
    use gpui::{point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let panel = browser.bounds(cx, "strip-peek").expect("the peeked strip");
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    exit_through_the_top(&browser, cx);
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);

    browser.host.set_pointer_in_window(Some(panel.center()));
    elapse(cx, crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 3);
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        peek.tick(std::time::Instant::now() + crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 2);
        assert!(
            peek.out && peek.leave_at.is_none(),
            "a pointer back over the strip is not on its way out"
        );
    });

    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    exit_through_the_top(&browser, cx);
    assert!(peek_is(&browser, true, false));
    browser
        .host
        .set_pointer_in_window(Some(point(px(400.0), px(300.0))));
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, true),
        "a pointer that went on down onto the page starts the close delay"
    );
}

#[gpui::test]
fn a_drag_leaving_through_the_top_edge_closes_the_strip_even_over_the_menu_bar(
    cx: &mut TestAppContext,
) {
    use gpui::{
        AppContext as _, InputEvent as _, Modifiers, MouseButton, VisualTestContext, point, px,
    };

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let tab = browser.active();
    let start = browser
        .bounds(cx, key("strip-tab", tab.as_str()))
        .expect("the active tab in the peeked strip")
        .center();
    cx.executor().advance_clock(super::support::CLICK_REACH);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(start, None, Modifiers::none());
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    let dragging = cx
        .update_window(browser.handle.into(), |_, window, cx| {
            for step in 1..=6 {
                window.dispatch_event(
                    gpui::MouseMoveEvent {
                        position: start + point(px(6.0 * step as f32), px(0.0)),
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::none(),
                    }
                    .to_platform_input(),
                    cx,
                );
            }
            cx.has_active_drag()
        })
        .expect("the window is open");
    assert!(dragging, "pulling a strip tab starts a drag");
    assert!(peek_is(&browser, true, false));
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    exit_through_the_top(&browser, cx);
    assert!(
        peek_is(&browser, true, true),
        "a drag that leaves the window is never held by the menu bar reach"
    );
}

#[gpui::test]
fn a_menu_bar_watch_still_running_never_cancels_the_close_a_tab_drag_started(
    cx: &mut TestAppContext,
) {
    use gpui::{
        AppContext as _, InputEvent as _, Modifiers, MouseButton, VisualTestContext, point, px,
    };

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let tab = browser.active();
    let start = browser
        .bounds(cx, key("strip-tab", tab.as_str()))
        .expect("the active tab in the peeked strip")
        .center();
    let above = point(px(200.0), px(-10.0));
    browser.host.set_pointer_in_window(Some(above));
    exit_through_the_top(&browser, cx);
    assert!(peek_is(&browser, true, false));

    cx.executor().advance_clock(super::support::CLICK_REACH);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(start, None, Modifiers::none());
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    let dragging = cx
        .update_window(browser.handle.into(), |_, window, cx| {
            for step in 1..=6 {
                window.dispatch_event(
                    gpui::MouseMoveEvent {
                        position: start + point(px(6.0 * step as f32), px(0.0)),
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::none(),
                    }
                    .to_platform_input(),
                    cx,
                );
            }
            window.dispatch_event(
                gpui::MouseMoveEvent {
                    position: above,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::none(),
                }
                .to_platform_input(),
                cx,
            );
            cx.has_active_drag()
        })
        .expect("the window is open");
    assert!(dragging, "pulling a strip tab starts a drag");
    assert!(
        peek_is(&browser, true, true),
        "dragging a tab up above the window starts the close delay"
    );

    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, true),
        "a menu bar watch that was running before the drag does not take back the drag's close"
    );
}

#[gpui::test]
fn an_exit_beyond_the_reach_is_taken_back_when_the_pointer_returns_to_the_reach(
    cx: &mut TestAppContext,
) {
    use gpui::{point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-60.0))));
    exit_through_the_top(&browser, cx);
    assert!(
        peek_is(&browser, true, true),
        "an exit that lands past the reach starts the close delay"
    );

    browser
        .host
        .set_pointer_in_window(Some(point(px(200.0), px(-10.0))));
    elapse(cx, crate::sidebar::tab_strip::PEEK_REACH_POLL * 2);
    assert!(
        peek_is(&browser, true, false),
        "a pointer back within the reach before the delay ends cancels the close without entering the window"
    );
    elapse(cx, crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 3);
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        peek.tick(std::time::Instant::now() + crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 2);
        assert!(
            peek.out,
            "the strip stays open for a pointer resting in the reach"
        );
    });
}

#[gpui::test]
fn a_drag_moving_over_a_closing_strip_does_not_reopen_it(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, VisualTestContext};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let panel = browser.bounds(cx, "strip-peek").expect("the peeked strip");
    let leaving = std::time::Instant::now();
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| peek.leave(leaving));
    VisualTestContext::from_window(browser.handle.into(), cx).simulate_mouse_move(
        panel.center(),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert_eq!(
            peek.leave_at,
            Some(leaving),
            "a move with a button held over the strip keeps its close delay running"
        );
    });
}

#[gpui::test]
fn leaving_the_top_edge_into_the_margin_beside_the_strip_starts_closing_it(
    cx: &mut TestAppContext,
) {
    use gpui::{Modifiers, VisualTestContext, point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let width = browser
        .handle
        .update(cx, |_, window, _| window.viewport_size().width)
        .expect("open");
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(point(width - px(2.0), px(2.0)), None, Modifiers::none());
    visual.simulate_mouse_move(
        point(
            width - px(2.0),
            px(crate::sidebar::tab_strip::PEEK_HOVER_HEIGHT + 4.0),
        ),
        None,
        Modifiers::none(),
    );
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.leave_at.is_some(),
            "a pointer that leaves the top edge into the margin beside the strip starts its close delay"
        );
    });
}

#[gpui::test]
fn leaving_the_strip_up_into_the_traffic_lights_starts_closing_it(cx: &mut TestAppContext) {
    use gpui::{Modifiers, VisualTestContext, point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let panel = browser.bounds(cx, "strip-peek").expect("the peeked strip");
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(
        point(panel.left() + px(20.0), panel.center().y),
        None,
        Modifiers::none(),
    );
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(peek.leave_at.is_none(), "the pointer is on the strip");
    });
    visual.simulate_mouse_move(
        point(panel.left() + px(20.0), px(2.0)),
        None,
        Modifiers::none(),
    );
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.leave_at.is_some(),
            "leaving the strip up into the traffic-light corner starts its close delay"
        );
    });
}

#[gpui::test]
fn a_pointer_resting_on_the_top_edge_keeps_the_strip_open_after_it_slides_over(
    cx: &mut TestAppContext,
) {
    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let half = crate::sidebar::tab_strip::PEEK_IN / 2;
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        peek.leave_at = None;
        peek.moved_at = Some(std::time::Instant::now() - half);
    });
    browser.redraw(cx);
    browser.redraw(cx);
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        peek.moved_at = Some(std::time::Instant::now() - crate::sidebar::tab_strip::PEEK_IN);
    });
    browser.redraw(cx);
    browser.redraw(cx);
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(peek.out);
        assert!(
            peek.leave_at.is_none(),
            "a pointer still on the top edge keeps the strip open once it has slid over"
        );
    });
}

#[gpui::test]
fn a_drag_inside_the_open_strip_keeps_it_open_until_the_drag_leaves_it(cx: &mut TestAppContext) {
    use gpui::{
        AppContext as _, InputEvent as _, Modifiers, MouseButton, VisualTestContext, point, px,
    };

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let tab = browser.active();
    let start = browser
        .bounds(cx, key("strip-tab", tab.as_str()))
        .expect("the active tab in the peeked strip")
        .center();
    cx.executor().advance_clock(super::support::CLICK_REACH);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(start, None, Modifiers::none());
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    let dragging = cx
        .update_window(browser.handle.into(), |_, window, cx| {
            for step in 1..=6 {
                window.dispatch_event(
                    gpui::MouseMoveEvent {
                        position: start + point(px(6.0 * step as f32), px(0.0)),
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::none(),
                    }
                    .to_platform_input(),
                    cx,
                );
            }
            cx.has_active_drag()
        })
        .expect("the window is open");
    assert!(dragging, "pulling a strip tab starts a drag");
    browser.redraw(cx);
    browser.redraw(cx);
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(peek.out);
        assert!(
            peek.leave_at.is_none(),
            "a drag inside the open strip keeps it open"
        );
    });
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.dispatch_event(
            gpui::MouseMoveEvent {
                position: point(px(400.0), px(300.0)),
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::none(),
            }
            .to_platform_input(),
            cx,
        );
    })
    .expect("the window is open");
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.leave_at.is_some(),
            "a drag that leaves the strip starts its close delay"
        );
    });
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.dispatch_event(
            gpui::MouseMoveEvent {
                position: start,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::none(),
            }
            .to_platform_input(),
            cx,
        );
    })
    .expect("the window is open");
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.leave_at.is_none(),
            "a drag that comes back before the delay ends keeps the strip open"
        );
        peek.tick(std::time::Instant::now() + crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 2);
        assert!(peek.out, "the strip stays open under the returned drag");
    });
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.dispatch_event(
            gpui::MouseUpEvent {
                position: point(px(400.0), px(300.0)),
                button: MouseButton::Left,
                modifiers: Modifiers::none(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
    })
    .expect("the window is open");
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.leave_at.is_some(),
            "releasing the drag outside the strip starts its close delay"
        );
        peek.tick(std::time::Instant::now() + crate::sidebar::tab_strip::PEEK_CLOSE_DELAY * 2);
        assert!(
            !peek.out,
            "the strip closes once the delay after the release passes"
        );
    });
}

#[gpui::test]
fn a_drag_out_of_the_window_past_the_top_right_edge_starts_closing_the_strip(
    cx: &mut TestAppContext,
) {
    use gpui::{AppContext as _, InputEvent as _, Modifiers, MouseButton, point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let width = browser
        .handle
        .update(cx, |_, window, _| window.viewport_size().width)
        .expect("open");
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.dispatch_event(
            gpui::MouseMoveEvent {
                position: point(width + px(20.0), px(2.0)),
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::none(),
            }
            .to_platform_input(),
            cx,
        );
    })
    .expect("the window is open");
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.leave_at.is_some(),
            "a drag past the window's top-right corner is off the top edge and starts the close delay"
        );
    });
}

#[gpui::test]
fn typing_over_the_strip_then_moving_onto_the_page_starts_closing_it(cx: &mut TestAppContext) {
    use gpui::{Modifiers, VisualTestContext, point, px};

    let browser = auto_hidden_top_strip_with_open_peek(cx);
    let panel = browser.bounds(cx, "strip-peek").expect("the peeked strip");
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(panel.center(), None, Modifiers::none());
    visual.simulate_keystrokes("x");
    browser.redraw(cx);
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(peek.out);
        assert!(
            peek.leave_at.is_none(),
            "typing over the strip keeps it open"
        );
    });
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(point(px(400.0), px(300.0)), None, Modifiers::none());
    crate::sidebar::tab_strip::with_peek(&browser.window, |peek| {
        assert!(
            peek.leave_at.is_some(),
            "moving from the strip onto the page after typing starts its close delay"
        );
    });
}
