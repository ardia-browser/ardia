use ardia_engine::{DevToolsLayout, Rect as EngineRect};
use ardia_state::docks::{DockEdge, DockOp};
use ardia_state::model::TabLayout;
use ardia_state::{Action, ProfileId, TabId};
use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext, point, px};
use serde_json::json;

use super::support::{Browser, SteppedClock, handle_of};

type Patch = ardia_state::settings::SettingsPatch;

fn with_work_profile(cx: &mut TestAppContext) -> (Browser, ProfileId, ProfileId) {
    let browser = Browser::open(cx);
    let home = browser
        .state()
        .window(browser.window.as_str())
        .expect("window")
        .profile_id
        .clone();
    browser.new_tab(cx, "https://home.test/");
    browser.act(
        cx,
        Action::CreateProfile {
            name: "Work".into(),
            color: Some(ardia_theme::ProfileColor::Green),
            icon: None,
        },
    );
    let work = browser
        .state()
        .profile_order
        .iter()
        .find(|p| **p != home)
        .cloned()
        .expect("the work profile");
    browser.redraw(cx);
    browser.settle_rows(cx);
    (browser, home, work)
}

fn end_input_hold(browser: &Browser, cx: &mut TestAppContext) {
    browser
        .handle
        .update(cx, |_, window, _| window.end_interactive_motion())
        .expect("open");
}

fn holds_interactive_motion(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser
        .handle
        .update(cx, |_, window, _| window.holds_interactive_motion())
        .expect("open")
}

#[gpui::test]
fn a_profile_switch_from_the_keyboard_slides_on_interactive_frames(cx: &mut TestAppContext) {
    let (browser, _, work) = with_work_profile(cx);
    end_input_hold(&browser, cx);
    browser.act(
        cx,
        Action::SwitchProfile {
            window: browser.window.clone(),
            profile: work,
        },
    );
    browser.redraw(cx);
    assert!(
        holds_interactive_motion(&browser, cx),
        "the profile slide and the sidebar page it follows draw past the power caps"
    );
}

#[gpui::test]
fn a_released_partial_sidebar_swipe_settles_on_interactive_frames(cx: &mut TestAppContext) {
    let (browser, home, _) = with_work_profile(cx);
    let at = browser.bounds(cx, "sidebar").expect("the sidebar").center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    let swipe = |dx: f32, phase, step: u64| gpui::ScrollEvent {
        position: at,
        delta: gpui::ScrollDelta::Pixels(point(px(dx), px(0.))),
        gesture_phase: phase,
        modifiers: Modifiers::none(),
        timestamp: Some(std::time::Duration::from_millis(200 * step)),
        ..gpui::ScrollEvent::default()
    };
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_event(swipe(0.0, gpui::ScrollPhase::Began, 1));
    for step in 2..5 {
        visual.simulate_event(swipe(-20.0, gpui::ScrollPhase::Changed, step));
    }
    visual.simulate_event(swipe(0.0, gpui::ScrollPhase::Ended, 5));
    visual.run_until_parked();
    assert_eq!(
        browser
            .state()
            .window(browser.window.as_str())
            .expect("window")
            .profile_id,
        home,
        "a slow partial swipe springs back to the page it started on"
    );
    let window = browser.window.as_str().to_owned();
    assert!(
        crate::sidebar::pager::with_pager(&window, |pager| pager.animating()),
        "the released swipe springs back"
    );
    end_input_hold(&browser, cx);
    browser.redraw(cx);
    assert!(
        holds_interactive_motion(&browser, cx),
        "the pager's spring after a released swipe draws past the power caps"
    );
}

#[gpui::test]
fn dock_slide_resizes_the_native_page_with_the_card(cx: &mut TestAppContext) {
    use crate::sidebar::motion_clock;
    use ardia_state::model::SidebarSide;
    use std::time::Duration;

    let _clock = SteppedClock::start();
    for side in [SidebarSide::Left, SidebarSide::Right] {
        let browser = Browser::open(cx);
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: ardia_state::settings::SettingsPatch::new().set("sidebarSide", side),
                from_sync: false,
            },
        );
        browser.host.set_native_views(
            browser.active(),
            Some(ardia_engine::NativeViewHandle(
                0x4400_0100 as *mut std::ffi::c_void,
            )),
            None,
        );
        let render = |cx: &mut TestAppContext| {
            browser.redraw(cx);
            browser
                .handle
                .update(cx, |_, window, _| {
                    let scene = window.rendered_scene().flatten_groups();
                    let page = scene.attached_native_views().next().expect("native page");
                    (
                        page.layout_size.width.0,
                        page.bounds
                            .intersect(&page.content_mask.bounds)
                            .size
                            .width
                            .0,
                    )
                })
                .expect("open")
        };
        let toggle = |cx: &mut TestAppContext| {
            browser.act(
                cx,
                Action::ToggleSidebar {
                    window: browser.window.clone(),
                },
            );
        };
        let docked = render(cx);
        assert_eq!(docked.0, docked.1);
        toggle(cx);
        assert_eq!(render(cx), docked);
        let mut last_width = docked.0;
        for _ in 0..3 {
            motion_clock::advance(Duration::from_millis(28));
            let (width, visible) = render(cx);
            assert_eq!(
                width, visible,
                "the undocking page isn't resized with the card"
            );
            assert!(
                width > last_width,
                "the undocking page didn't grow with the card"
            );
            last_width = width;
        }
        let page = browser.bounds(cx, "page").expect("page clip");
        let (covered, exposed) = if side == SidebarSide::Left {
            (page.left() - px(5.0), page.left() + px(5.0))
        } else {
            (page.right() + px(5.0), page.right() - px(5.0))
        };
        assert!(
            cx.hit_test_native_view(browser.handle.into(), point(covered, page.center().y))
                .is_none()
        );
        assert!(
            cx.hit_test_native_view(browser.handle.into(), point(exposed, page.center().y))
                .is_some()
        );
        let corner = if side == SidebarSide::Left {
            page.left() + px(1.0)
        } else {
            page.right() - px(1.0)
        };
        assert!(
            cx.hit_test_native_view(
                browser.handle.into(),
                point(corner, page.bottom() - px(1.0))
            )
            .is_none()
        );
        toggle(cx);
        assert_eq!(render(cx), (last_width, last_width));
        for _ in 0..3 {
            motion_clock::advance(Duration::from_millis(30));
            let (width, visible) = render(cx);
            assert_eq!(
                width, visible,
                "the docking page isn't resized with the card"
            );
            assert!(
                width < last_width,
                "the docking page didn't shrink with the sidebar"
            );
            last_width = width;
        }
        motion_clock::advance(Duration::from_millis(200));
        assert_eq!(render(cx), docked);
        toggle(cx);
        motion_clock::advance(Duration::from_millis(200));
        let expanded = render(cx);
        assert_eq!(expanded.0, expanded.1);
        assert!(expanded.0 > last_width);
        browser
            .handle
            .update(cx, |_, window, _| window.remove_window())
            .expect("open");
    }
}

#[gpui::test]
fn dock_slide_holds_a_slow_page_at_one_width_and_resizes_it_once_at_the_end(
    cx: &mut TestAppContext,
) {
    use super::usage_sharing::{Sharing, sharing_on};
    use crate::sidebar::motion_clock;
    use std::time::Duration;

    let sharing = sharing_on("dock-slide-held-page");
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.host.set_native_views(
        browser.active(),
        Some(ardia_engine::NativeViewHandle(
            0x4400_0200 as *mut std::ffi::c_void,
        )),
        None,
    );
    let render = |cx: &mut TestAppContext| {
        browser.redraw(cx);
        browser
            .handle
            .update(cx, |_, window, _| {
                let scene = window.rendered_scene().flatten_groups();
                let page = scene.attached_native_views().next().expect("native page");
                (
                    page.layout_size.width.0,
                    page.bounds
                        .intersect(&page.content_mask.bounds)
                        .size
                        .width
                        .0,
                )
            })
            .expect("open")
    };
    let slide = |cx: &mut TestAppContext| {
        browser.act(
            cx,
            Action::ToggleSidebar {
                window: browser.window.clone(),
            },
        );
        let mut frames = vec![render(cx)];
        for _ in 0..8 {
            motion_clock::advance(Duration::from_millis(30));
            frames.push(render(cx));
        }
        frames
    };
    let widths = |frames: &[(f32, f32)]| {
        let mut widths: Vec<f32> = frames.iter().map(|frame| frame.0).collect();
        widths.dedup();
        widths
    };

    browser
        .host
        .set_resize_ack_latency(browser.active(), Some(Duration::from_millis(40)));
    let docked = render(cx);
    assert_eq!(docked.0, docked.1);
    let out = slide(cx);
    assert!(
        widths(&out).len() >= 5,
        "a page that lays out fast isn't resized on every frame: {out:?}"
    );
    assert!(
        out.iter().all(|(width, visible)| width == visible),
        "{out:?}"
    );
    let expanded = *out.last().expect("frames");
    assert!(expanded.0 > docked.0);
    let back = slide(cx);
    assert!(
        widths(&back).len() >= 5,
        "a page that lays out fast isn't resized on every frame: {back:?}"
    );
    assert_eq!(*back.last().expect("frames"), docked);
    let counts = sharing.taken();
    assert_eq!(Sharing::count_of(&counts, "sidebar_slides"), 2);
    assert_eq!(
        Sharing::count_of(&counts, "sidebar_slides_held_page_width"),
        0
    );
    let timings = sharing.timings_taken();
    assert_eq!(
        Sharing::count_of(&timings, "sidebar_slide_page_resize_ack_n"),
        2
    );
    assert_eq!(
        Sharing::count_of(&timings, "sidebar_slide_page_resize_ack_max"),
        40
    );

    browser
        .host
        .set_resize_ack_latency(browser.active(), Some(Duration::from_millis(450)));
    let out = slide(cx);
    assert_eq!(
        widths(&out),
        vec![expanded.0],
        "a page that lays out slowly is resized more than once as the sidebar leaves"
    );
    assert!(
        out[..6].iter().all(|(width, visible)| visible < width),
        "the held page isn't clipped to the card: {out:?}"
    );
    assert_eq!(*out.last().expect("frames"), expanded);
    let back = slide(cx);
    assert_eq!(
        widths(&back),
        vec![expanded.0, docked.0],
        "a page that lays out slowly isn't held until the sidebar lands"
    );
    assert!(
        back[..7].iter().all(|(width, _)| *width == expanded.0),
        "{back:?}"
    );
    assert_eq!(*back.last().expect("frames"), docked);
    let counts = sharing.taken();
    assert_eq!(Sharing::count_of(&counts, "sidebar_slides"), 2);
    assert_eq!(
        Sharing::count_of(&counts, "sidebar_slides_held_page_width"),
        2
    );
    let timings = sharing.timings_taken();
    assert_eq!(
        Sharing::count_of(&timings, "sidebar_slide_page_resize_ack_n"),
        2
    );
    assert_eq!(
        Sharing::count_of(&timings, "sidebar_slide_page_resize_ack_max"),
        450
    );
    browser
        .handle
        .update(cx, |_, window, _| window.remove_window())
        .expect("open");
}

#[gpui::test]
fn dock_slide_resizes_split_viewports_with_the_card_and_follows_live_window_resize(
    cx: &mut TestAppContext,
) {
    use crate::sidebar::motion_clock;
    use ardia_state::model::Orientation;
    use std::time::Duration;

    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let first = browser.active();
    let second = browser.new_tab(cx, "https://second.test/");
    for (i, tab) in [first.clone(), second.clone()].into_iter().enumerate() {
        browser.host.set_native_views(
            tab,
            Some(ardia_engine::NativeViewHandle(
                (0x4400_0300 + i * 32) as *mut std::ffi::c_void,
            )),
            None,
        );
    }
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![first, second],
            orientation: Orientation::Horizontal,
        },
    );
    let visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_resize(gpui::size(px(1150.0), px(820.0)));
    visual.simulate_scale_factor_change(1.5);
    let widths = |cx: &mut TestAppContext| {
        browser.redraw(cx);
        let pages = browser
            .handle
            .update(cx, |_, window, _| {
                let scene = window.rendered_scene().flatten_groups();
                scene
                    .attached_native_views()
                    .map(|page| page.layout_size.width.0)
                    .collect::<Vec<_>>()
            })
            .expect("open");
        assert_eq!(pages.len(), 2, "a split pane went missing");
        assert!(
            pages.iter().all(|width| width.is_finite() && *width > 0.0),
            "a split pane lost its width: {pages:?}"
        );
        pages
    };
    let toggle = |cx: &mut TestAppContext| {
        browser.act(
            cx,
            Action::ToggleSidebar {
                window: browser.window.clone(),
            },
        );
    };
    let docked = widths(cx);
    let all =
        |a: &[f32], b: &[f32], f: fn(f32, f32) -> bool| a.iter().zip(b).all(|(x, y)| f(*x, *y));
    toggle(cx);
    motion_clock::advance(Duration::from_millis(55));
    let growing = widths(cx);
    assert!(
        all(&growing, &docked, |x, y| x > y),
        "undocking split panes aren't resized with the card"
    );
    visual.simulate_resize(gpui::size(px(1030.0), px(730.0)));
    let resized = widths(cx);
    assert!(all(&resized, &growing, |x, y| x < y));
    motion_clock::advance(Duration::from_millis(55));
    let later = widths(cx);
    assert!(all(&later, &resized, |x, y| x > y));
    motion_clock::advance(Duration::from_millis(150));
    let expanded = widths(cx);
    motion_clock::advance(Duration::from_millis(50));
    assert_eq!(widths(cx), expanded);
    toggle(cx);
    motion_clock::advance(Duration::from_millis(55));
    let docking = widths(cx);
    assert!(
        all(&docking, &expanded, |x, y| x < y),
        "docking split panes aren't resized with the card"
    );
    motion_clock::advance(Duration::from_millis(200));
    assert!(all(&widths(cx), &docking, |x, y| x < y));
}

#[gpui::test]
fn dock_slide_rechecks_the_hold_when_the_shown_tab_changes_or_the_slide_turns_back(
    cx: &mut TestAppContext,
) {
    use super::usage_sharing::{Sharing, sharing_on};
    use crate::sidebar::motion_clock;
    use std::time::Duration;

    let sharing = sharing_on("dock-slide-held-switch");
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let fast = browser.active();
    let slow = browser.new_tab(cx, "https://slow-layout.test/");
    for (i, tab) in [fast.clone(), slow.clone()].into_iter().enumerate() {
        browser.host.set_native_views(
            tab,
            Some(ardia_engine::NativeViewHandle(
                (0x4400_0500 + i * 32) as *mut std::ffi::c_void,
            )),
            None,
        );
    }
    browser
        .host
        .set_resize_ack_latency(fast.clone(), Some(Duration::from_millis(40)));
    browser
        .host
        .set_resize_ack_latency(slow.clone(), Some(Duration::from_millis(450)));
    let show = |cx: &mut TestAppContext, tab: &ardia_state::TabId| {
        browser.act(cx, Action::ActivateTab { tab: tab.clone() });
    };
    let width = |cx: &mut TestAppContext| {
        browser.redraw(cx);
        browser
            .handle
            .update(cx, |_, window, _| {
                let scene = window.rendered_scene().flatten_groups();
                scene
                    .attached_native_views()
                    .next()
                    .expect("native page")
                    .layout_size
                    .width
                    .0
            })
            .expect("open")
    };
    let toggle = |cx: &mut TestAppContext| {
        browser.act(
            cx,
            Action::ToggleSidebar {
                window: browser.window.clone(),
            },
        );
    };
    let step = |cx: &mut TestAppContext| {
        motion_clock::advance(Duration::from_millis(30));
        width(cx)
    };

    show(cx, &fast);
    let docked = width(cx);
    toggle(cx);
    motion_clock::advance(Duration::from_millis(400));
    let undocked = width(cx);
    toggle(cx);
    motion_clock::advance(Duration::from_millis(400));
    assert_eq!(width(cx), docked);
    assert!(undocked > docked);
    let _ = sharing.taken();
    let _ = sharing.timings_taken();

    toggle(cx);
    let mut fast_widths = vec![width(cx), step(cx), step(cx)];
    fast_widths.dedup();
    assert_eq!(
        fast_widths.len(),
        3,
        "the fast page isn't resized every frame before the switch: {fast_widths:?}"
    );
    show(cx, &slow);
    let mut after_switch = vec![width(cx)];
    for _ in 0..4 {
        after_switch.push(step(cx));
    }
    assert!(
        after_switch.iter().all(|w| *w == undocked),
        "switching to a slow page mid-slide didn't hold it at the undocked width: {after_switch:?}"
    );
    motion_clock::advance(Duration::from_millis(200));
    assert_eq!(width(cx), undocked);

    toggle(cx);
    let held = [width(cx), step(cx)];
    assert_eq!(
        held,
        [undocked, undocked],
        "the slow page isn't held as the sidebar docks"
    );
    show(cx, &fast);
    let mut after_switch = vec![width(cx)];
    for _ in 0..3 {
        after_switch.push(step(cx));
    }
    assert!(
        after_switch.windows(2).all(|pair| pair[1] < pair[0]),
        "switching to a fast page mid-slide didn't let it resize every frame: {after_switch:?}"
    );
    assert!(after_switch[0] < undocked);
    motion_clock::advance(Duration::from_millis(200));
    assert_eq!(width(cx), docked);

    let counts = sharing.taken();
    assert_eq!(Sharing::count_of(&counts, "sidebar_slides"), 2);
    assert_eq!(
        Sharing::count_of(&counts, "sidebar_slides_held_page_width"),
        2,
        "a slide that turns held mid-way counts once, and so does one held from its start"
    );

    show(cx, &slow);
    assert_eq!(width(cx), docked);
    toggle(cx);
    let mut outgoing = vec![width(cx), step(cx), step(cx)];
    toggle(cx);
    outgoing.push(width(cx));
    for _ in 0..2 {
        outgoing.push(step(cx));
    }
    assert!(
        outgoing.iter().all(|w| *w == undocked),
        "a slide turned back mid-way changed the slow page's width before it landed: {outgoing:?}"
    );
    motion_clock::advance(Duration::from_millis(300));
    assert_eq!(
        width(cx),
        docked,
        "the turned-back slide didn't resize the page once it landed"
    );
    let counts = sharing.taken();
    assert_eq!(Sharing::count_of(&counts, "sidebar_slides"), 2);
    assert_eq!(
        Sharing::count_of(&counts, "sidebar_slides_held_page_width"),
        2
    );

    toggle(cx);
    let mut held_through = vec![width(cx), step(cx)];
    browser
        .host
        .set_resize_ack_latency(slow, Some(Duration::from_millis(20)));
    for _ in 0..4 {
        held_through.push(step(cx));
    }
    assert!(
        held_through.iter().all(|w| *w == undocked),
        "a fast ack for the same page mid-slide released its hold: {held_through:?}"
    );
    motion_clock::advance(Duration::from_millis(200));
    assert_eq!(width(cx), undocked);
    toggle(cx);
    let next_slide = [width(cx), step(cx), step(cx)];
    assert!(
        next_slide[1] < next_slide[0] && next_slide[2] < next_slide[1],
        "the next slide didn't use the page's new fast ack: {next_slide:?}"
    );
    motion_clock::advance(Duration::from_millis(300));
    assert_eq!(width(cx), docked);
    let counts = sharing.taken();
    assert_eq!(Sharing::count_of(&counts, "sidebar_slides"), 2);
    assert_eq!(
        Sharing::count_of(&counts, "sidebar_slides_held_page_width"),
        1
    );
    browser
        .handle
        .update(cx, |_, window, _| window.remove_window())
        .expect("open");
}

#[gpui::test]
fn dock_slide_holds_slow_split_panes_at_their_undocked_widths(cx: &mut TestAppContext) {
    use crate::sidebar::motion_clock;
    use ardia_state::model::Orientation;
    use std::time::Duration;

    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let first = browser.active();
    let second = browser.new_tab(cx, "https://second-slow.test/");
    for (i, tab) in [first.clone(), second.clone()].into_iter().enumerate() {
        browser.host.set_native_views(
            tab,
            Some(ardia_engine::NativeViewHandle(
                (0x4400_0700 + i * 32) as *mut std::ffi::c_void,
            )),
            None,
        );
    }
    browser
        .host
        .set_resize_ack_latency(first.clone(), Some(Duration::from_millis(30)));
    browser
        .host
        .set_resize_ack_latency(second.clone(), Some(Duration::from_millis(600)));
    browser.act(
        cx,
        Action::SplitTabs {
            tabs: vec![first, second],
            orientation: Orientation::Horizontal,
        },
    );
    let widths = |cx: &mut TestAppContext| {
        browser.redraw(cx);
        let pages = browser
            .handle
            .update(cx, |_, window, _| {
                let scene = window.rendered_scene().flatten_groups();
                scene
                    .attached_native_views()
                    .map(|page| page.layout_size.width.0)
                    .collect::<Vec<_>>()
            })
            .expect("open");
        assert_eq!(pages.len(), 2, "a split pane went missing");
        assert!(
            pages.iter().all(|width| width.is_finite() && *width > 0.0),
            "a split pane lost its width: {pages:?}"
        );
        pages
    };
    let toggle = |cx: &mut TestAppContext| {
        browser.act(
            cx,
            Action::ToggleSidebar {
                window: browser.window.clone(),
            },
        );
    };
    let docked = widths(cx);
    toggle(cx);
    motion_clock::advance(Duration::from_millis(400));
    let undocked = widths(cx);
    assert!(undocked.iter().zip(&docked).all(|(u, d)| u > d));
    toggle(cx);
    motion_clock::advance(Duration::from_millis(400));
    assert_eq!(widths(cx), docked);

    toggle(cx);
    let mut frames = vec![widths(cx)];
    for _ in 0..6 {
        motion_clock::advance(Duration::from_millis(30));
        frames.push(widths(cx));
    }
    assert!(
        frames.iter().all(|panes| *panes == undocked),
        "split panes with a slow page aren't held at their undocked widths: {frames:?}"
    );
    motion_clock::advance(Duration::from_millis(100));
    assert_eq!(widths(cx), undocked);

    toggle(cx);
    let mut frames = vec![widths(cx)];
    for _ in 0..6 {
        motion_clock::advance(Duration::from_millis(30));
        frames.push(widths(cx));
    }
    assert!(
        frames.iter().all(|panes| *panes == undocked),
        "split panes with a slow page resized before the sidebar landed: {frames:?}"
    );
    motion_clock::advance(Duration::from_millis(100));
    assert_eq!(widths(cx), docked);
}

#[gpui::test]
fn the_arc_sidebar_shows_as_fast_as_it_hides_and_turns_back_mid_slide(cx: &mut TestAppContext) {
    use crate::sidebar::motion_clock;
    use ardia_state::model::EffectiveLayout;
    use ardia_state::settings::SettingsPatch;
    use std::time::Duration;

    let _clock = SteppedClock::start();
    let layouts = [
        (
            "addressBar",
            serde_json::json!("sidebar"),
            EffectiveLayout::ArcSidebar,
        ),
        (
            "minimalismMode",
            serde_json::json!(true),
            EffectiveLayout::ArcSidebar,
        ),
        (
            "addressBar",
            serde_json::json!("toolbar"),
            EffectiveLayout::Sidebar,
        ),
    ];
    for (key, value, layout) in layouts {
        let browser = Browser::open(cx);
        browser.act(
            cx,
            Action::UpdateSettings {
                patch: SettingsPatch::new().set(key, value),
                from_sync: false,
            },
        );
        assert_eq!(
            browser.state().effective_layout(browser.window.as_str()),
            layout
        );
        browser.host.set_native_views(
            browser.active(),
            Some(ardia_engine::NativeViewHandle(
                0x4400_0500 as *mut std::ffi::c_void,
            )),
            None,
        );
        let width = |cx: &mut TestAppContext| {
            browser.redraw(cx);
            browser
                .handle
                .update(cx, |_, window, _| {
                    let scene = window.rendered_scene().flatten_groups();
                    let page = scene.attached_native_views().next().expect("native page");
                    page.layout_size.width.0
                })
                .expect("open")
        };
        let toggle = |cx: &mut TestAppContext| {
            browser.act(
                cx,
                Action::ToggleSidebar {
                    window: browser.window.clone(),
                },
            );
        };
        let at = |cx: &mut TestAppContext, ms: u64| {
            motion_clock::advance(Duration::from_millis(ms));
            width(cx)
        };
        let docked = width(cx);
        toggle(cx);
        motion_clock::advance(Duration::from_millis(400));
        let hidden = width(cx);
        assert!(hidden > docked, "{layout:?}: hiding didn't widen the page");
        toggle(cx);
        motion_clock::advance(Duration::from_millis(400));
        assert_eq!(
            width(cx),
            docked,
            "{layout:?}: the sidebar didn't come back"
        );

        toggle(cx);
        let hide_mid = at(cx, 50);
        assert!(
            hide_mid > docked && hide_mid < hidden,
            "{layout:?}: {hide_mid}"
        );
        let hide_done = at(cx, 50);
        toggle(cx);
        let show_mid = at(cx, 50);
        assert!(
            show_mid > docked && show_mid < hidden,
            "{layout:?}: {show_mid}"
        );
        let show_done = at(cx, 50);
        if layout == EffectiveLayout::ArcSidebar {
            assert_eq!(
                hide_done, hidden,
                "{layout:?}: the hide isn't over at 100 ms"
            );
            assert_eq!(
                show_done, docked,
                "{layout:?}: the show isn't over at 100 ms"
            );
            let hide_progress = (hide_mid - docked) / (hidden - docked);
            let show_progress = (hidden - show_mid) / (hidden - docked);
            assert!(
                (hide_progress - 0.875).abs() < 0.01 && (show_progress - 0.875).abs() < 0.01,
                "{layout:?}: the show doesn't mirror the hide's ease-out: {hide_progress} vs {show_progress}"
            );
        } else {
            assert!(hide_done < hidden && show_done > docked, "{layout:?}");
        }
        motion_clock::advance(Duration::from_millis(400));
        assert_eq!(width(cx), docked);

        toggle(cx);
        let turned_at = at(cx, 30);
        assert!(
            turned_at > docked && turned_at < hidden,
            "{layout:?}: {turned_at}"
        );
        toggle(cx);
        assert_eq!(
            width(cx),
            turned_at,
            "{layout:?}: turning back mid-slide jumped"
        );
        let returning = at(cx, 20);
        let arc = layout == EffectiveLayout::ArcSidebar;
        assert!(
            returning >= docked && (returning < turned_at || !arc && returning <= turned_at),
            "{layout:?}: turning back didn't head straight home: {returning}"
        );
        let settle = if arc { 80 } else { 180 };
        assert_eq!(
            at(cx, settle),
            docked,
            "{layout:?}: turning back overran its slide"
        );
        browser
            .handle
            .update(cx, |_, window, _| window.remove_window())
            .expect("open");
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PageFrame {
    width: f32,
    bounds: [f32; 2],
    shown: [f32; 2],
    vis: [f32; 2],
    clip: bool,
    corners: [f32; 4],
}

struct BlankDock;
impl gpui::Render for BlankDock {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div()
    }
}

struct ResetScale;
impl Drop for ResetScale {
    fn drop(&mut self) {
        crate::scale::set(1.0);
    }
}

fn snap_dev(value: gpui::Pixels, scale: f32) -> f32 {
    let scaled = f32::from(value) * scale;
    (scaled.abs() - 0.5).ceil().copysign(scaled)
}

fn tick(ms: u64) {
    crate::sidebar::motion_clock::advance(std::time::Duration::from_millis(ms));
}

fn setup_layout(b: &Browser, layout: TabLayout, patch: Patch, cx: &mut TestAppContext) {
    let window = Some(b.window.clone());
    b.act(cx, Action::SetTabLayout { window, layout });
    b.act(
        cx,
        Action::UpdateSettings {
            patch,
            from_sync: false,
        },
    );
}

fn resize_win(b: &Browser, w: f32, scale: Option<f32>, cx: &mut TestAppContext) {
    cx.simulate_window_resize(b.handle.into(), gpui::size(px(w), px(820.0)));
    if let Some(s) = scale {
        cx.simulate_window_scale_factor_change(b.handle.into(), s);
    }
}

fn set_dt(b: &Browser, tab: &TabId, kind: u8, span: f64, (w, h): (f64, f64)) {
    let r = EngineRect::new;
    let dt = match kind {
        0 => DevToolsLayout {
            page: r(0.0, 0.0, w, h - span),
            devtools: r(0.0, h - span, w, span),
        },
        1 => DevToolsLayout {
            page: r(0.0, 0.0, w - span, h),
            devtools: r(w - span, 0.0, span, h),
        },
        _ => DevToolsLayout {
            devtools: r(0.0, 0.0, span, h),
            page: r(span, 0.0, w - span, h),
        },
    };
    b.host.set_devtools_layout(tab.clone(), Some(dt));
}

fn open_test_dock(
    b: &Browser,
    edge: DockEdge,
    id: &'static str,
    size: f32,
    cx: &mut TestAppContext,
) -> crate::chrome_slots::SlotHandle {
    let h = cx.update(|cx| {
        let p = crate::chrome_slots::DockPanel {
            id: id.into(),
            title: id.into(),
            owner: "plugin:test".into(),
            view: cx.new(|_| BlankDock).into(),
        };
        crate::chrome_slots::register_dock_panel(edge, p, cx)
    });
    let op = DockOp::Resize { edge, size };
    b.act(
        cx,
        Action::Dock {
            window: b.window.clone(),
            op,
        },
    );
    h
}

struct PanelProbe<'a> {
    browser: &'a Browser,
    targets: &'a [(&'a TabId, String)],
    overlay: Option<(usize, usize)>,
}

impl<'a> PanelProbe<'a> {
    fn read(&mut self, cx: &mut TestAppContext) -> Vec<PageFrame> {
        self.browser.redraw(cx);
        let wid = self.browser.handle.window_id();
        let (mut checked, watch) = (0usize, self.overlay.map(|(i, _)| i));
        let frames = self
            .browser
            .handle
            .update(cx, |view, window, cx| {
                let scale = window.scale_factor();
                let scene = window.rendered_scene().flatten_groups();
                self.targets
                    .iter()
                    .enumerate()
                    .map(|(idx, (tab, sel))| {
                        let id = view.natives.view_of(*tab, wid, cx).expect("native").id();
                        let vis = window.debug_bounds(sel.as_str()).expect(sel);
                        let v = [snap_dev(vis.left(), scale), snap_dev(vis.right(), scale)];
                        if watch == Some(idx) && view.ui.native_page.is_some() {
                            let e = window.debug_bounds("agent-edge").expect("agent-edge");
                            let eb = [snap_dev(e.left(), scale), snap_dev(e.right(), scale)];
                            assert_eq!(eb, v, "{sel}: agent-edge drifted");
                            checked += 1;
                        }
                        let nv = scene
                            .attached_native_views()
                            .find(|n| n.id == id)
                            .expect("nv");
                        let s = nv.bounds.intersect(&nv.content_mask.bounds);
                        let (l, sl, r) = (nv.bounds.origin.x.0, s.origin.x.0, nv.hole_corner_radii);
                        PageFrame {
                            width: nv.layout_size.width.0,
                            bounds: [l, l + nv.bounds.size.width.0],
                            shown: [sl, sl + s.size.width.0],
                            vis: v,
                            clip: nv.round_visible_clip,
                            corners: [
                                r.top_left.0,
                                r.top_right.0,
                                r.bottom_right.0,
                                r.bottom_left.0,
                            ],
                        }
                    })
                    .collect()
            })
            .expect("open");
        if let Some((_, hits)) = &mut self.overlay {
            *hits += checked;
        }
        frames
    }

    fn pair(&self, tab: &TabId, cx: &mut TestAppContext) -> ((bool, [f32; 4]), (bool, [f32; 4])) {
        self.browser.redraw(cx);
        let wid = self.browser.handle.window_id();
        self.browser
            .handle
            .update(cx, |v, window, cx| {
                let pid = v.natives.view_of(tab, wid, cx).expect("page").id();
                let scene = window.rendered_scene().flatten_groups();
                let views: Vec<_> = scene.attached_native_views().collect();
                assert_eq!(views.len(), 2);
                let pick = |is_pg| {
                    let nv = views.iter().find(|n| (n.id == pid) == is_pg).expect("nv");
                    let r = nv.hole_corner_radii;
                    (
                        nv.round_visible_clip,
                        [
                            r.top_left.0,
                            r.top_right.0,
                            r.bottom_right.0,
                            r.bottom_left.0,
                        ],
                    )
                };
                (pick(true), pick(false))
            })
            .expect("open")
    }

    fn step(&mut self, ms: u64, cx: &mut TestAppContext) -> Vec<PageFrame> {
        tick(ms);
        self.read(cx)
    }

    fn slide(&mut self, open: bool, steps: &[u64], cx: &mut TestAppContext) -> Vec<Vec<PageFrame>> {
        self.browser.host.set_side_panel(
            self.browser.window.clone(),
            open.then(|| crate::host_data::SidePanelView {
                extension_id: "reading-notes".into(),
                title: "Reading Notes".into(),
                icon: None,
                view: Some(handle_of(0x4500_0200)),
            }),
        );
        let mut frames = vec![self.read(cx)];
        for &ms in steps {
            frames.push(self.step(ms, cx));
        }
        frames
    }

    fn set_agent(&mut self, idx: Option<usize>) {
        self.overlay = idx.map(|i| (i, 0));
        if self.targets.len() > 1 {
            for (i, (tab, _)) in self.targets.iter().enumerate() {
                let ov = crate::window::page_overlays::PageOverlay {
                    agent: idx == Some(i),
                    ..Default::default()
                };
                self.browser.host.set_page_overlay((*tab).clone(), ov);
            }
        }
    }

    fn hit_edge(&self, cx: &TestAppContext, right: bool, top: bool, case: &str) {
        let b = self.browser.bounds(cx, "page").expect("page");
        let hits = |x, y| {
            cx.hit_test_native_view(self.browser.handle.into(), point(x, y))
                .is_some()
        };
        let (edge, dir) = if right {
            (b.right(), 1.0)
        } else {
            (b.left(), -1.0)
        };
        assert!(!hits(edge + px(5.0 * dir), b.center().y), "{case}");
        assert!(hits(edge - px(5.0 * dir), b.center().y), "{case}");
        assert!(!hits(edge - px(dir), b.bottom() - px(1.0)), "{case}");
        assert!(!top || !hits(edge - px(dir), b.top() + px(1.0)), "{case}");
    }

    fn cycle(
        &mut self,
        steps: &[u64],
        fixed_left: bool,
        full: Option<bool>,
        case: &str,
        cx: &mut TestAppContext,
    ) {
        let (is_split, sw) = (self.targets.len() > 1, |f: PageFrame| {
            f.shown[1] - f.shown[0]
        });
        let held = |b: &Browser, cx: &TestAppContext| {
            b.handle
                .read_with(cx, |v, _| v.ui.native_page.is_some())
                .expect("open")
        };
        self.set_agent(is_split.then_some(0));
        let closed = self.read(cx);
        assert!(!held(self.browser, cx), "{case}");
        if full.is_some() {
            let c = closed[0];
            assert_eq!(
                (c.width, c.bounds[0], c.clip),
                (sw(c), c.shown[0], false),
                "{case}"
            );
        }
        let open_rows = self.slide(true, steps, cx);
        assert!(!held(self.browser, cx), "{case}");
        let open = open_rows.last().expect("open").clone();
        assert!(
            closed
                .iter()
                .zip(&open)
                .all(|(c, o)| o.width < c.width && !o.clip),
            "{case}"
        );
        let mut all = Vec::new();
        let mut check = |head: Option<&[PageFrame]>,
                         rows: Vec<Vec<PageFrame>>,
                         seq: &[usize],
                         end: &[PageFrame]| {
            for (i, (&c, &o)) in closed.iter().zip(&open).enumerate() {
                let pair = [c.width, o.width];
                let mut got: Vec<f32> = head
                    .into_iter()
                    .map(|r| r[i].width)
                    .chain(rows.iter().map(|r| r[i].width))
                    .collect();
                got.dedup();
                assert_eq!(
                    got,
                    seq.iter().map(|&k| pair[k]).collect::<Vec<_>>(),
                    "{case} p{i}"
                );
            }
            assert_eq!(rows.last().expect("end").as_slice(), end, "{case}");
            all.extend(rows);
        };
        if full.is_some() {
            let (o, c) = (open[0], closed[0]);
            assert_eq!((o.width, o.bounds[0]), (sw(o), c.bounds[0]), "{case}");
            assert!(
                open_rows.iter().any(|r| sw(r[0]) < r[0].width - 1.0),
                "{case}"
            );
            let (wid, sp) = (
                self.browser.handle.window_id(),
                TabId::new("extension-side-panel"),
            );
            assert!(
                self.browser
                    .handle
                    .read_with(cx, |v, cx| v.popup_natives.view_of(&sp, wid, cx).is_some())
                    .expect("open"),
                "{case}"
            );
            for (w, narrow) in [(440.0, true), (360.0, false)] {
                let patch = Patch::new().set("extensionSidePanelWidth", json!(w));
                self.browser.act(
                    cx,
                    Action::UpdateSettings {
                        patch,
                        from_sync: false,
                    },
                );
                let f = self.read(cx);
                if narrow {
                    assert!(f[0].width == sw(f[0]) && f[0].width < o.width, "{case}");
                } else {
                    assert_eq!(f, open, "{case}");
                }
            }
        }
        check(Some(&closed), open_rows, &[0, 1], &open);

        if full.is_some() || is_split {
            let mut rows = self.slide(false, &[25, 25], cx);
            assert!(held(self.browser, cx), "{case}");
            if let Some(top) = full {
                let m = rows.last().expect("mid")[0];
                assert!(
                    m.width == closed[0].width && sw(m) < closed[0].width - 1.0 && m.clip,
                    "{case}"
                );
                self.hit_edge(cx, true, top, case);
            }
            rows.extend(self.slide(true, steps, cx));
            check(Some(&open), rows, &[1, 0, 1], &open);
        }
        assert!(
            self.overlay.is_none_or(|(_, n)| n > 0),
            "{case}: first overlay"
        );

        self.set_agent(is_split.then_some(1));
        let close_rows = self.slide(false, steps, cx);
        assert!(!held(self.browser, cx), "{case}");
        check(Some(&open), close_rows, &[1, 0], &closed);

        let mut ro_rows = self.slide(true, &[25, 25], cx);
        assert!(
            full.is_none() || sw(ro_rows.last().expect("mid")[0]) < closed[0].width - 1.0,
            "{case}"
        );
        ro_rows.extend(self.slide(false, steps, cx));
        check(None, ro_rows, &[0], &closed);
        assert!(
            self.overlay.is_none_or(|(_, n)| n > 0),
            "{case}: second overlay"
        );

        for row in &all {
            for (&f, &c) in row.iter().zip(&closed) {
                assert!(!fixed_left || f.bounds[0] == c.bounds[0], "{case}: {f:?}");
                assert!(
                    f.bounds[0] <= f.vis[0] && f.bounds[1] >= f.vis[1],
                    "{case}: {f:?}"
                );
                assert_eq!(f.shown, f.vis, "{case}: {f:?}");
                assert!(sw(f) >= f.width - 0.5 || f.clip, "{case}: {f:?}");
            }
        }
    }
}

fn check_devtools_docking(
    probe: &mut PanelProbe<'_>,
    tab: &TabId,
    bar: &str,
    cx: &mut TestAppContext,
) {
    let b = probe.browser;
    let toggle = |cx: &mut TestAppContext| {
        let window = b.window.clone();
        b.act(cx, Action::ToggleSidebar { window });
        b.redraw(cx);
    };
    let psize = |cx: &TestAppContext| {
        let s = b.bounds(cx, "page").expect("page").size;
        (f32::from(s.width).into(), f32::from(s.height).into())
    };
    let (ph, dh) = (Some(handle_of(0x4500_0100)), Some(handle_of(0x4500_0101)));
    b.host.set_native_views(tab.clone(), ph, dh);
    b.host
        .set_resize_ack_latency(tab.clone(), Some(std::time::Duration::from_millis(450)));
    if bar == "toolbar" {
        set_dt(b, tab, 1, 200.0, psize(cx));
        let p = probe.slide(true, &[10], cx).pop().expect("dt")[0];
        let c = probe.step(65, cx)[0];
        assert!(
            p.clip && p.corners[2] == 0.0 && p.corners[3] > 0.0 && c.clip && c.corners[2] > 0.0
        );
        probe.hit_edge(cx, true, false, "right-dt");
        let _ = probe.step(100, cx);
        let _ = probe.slide(false, &[160], cx);

        toggle(cx);
        let _ = probe.step(300, cx);
        set_dt(b, tab, 2, 120.0, psize(cx));
        toggle(cx);
        let p = probe.step(40, cx)[0];
        let c = probe.step(110, cx)[0];
        assert!(
            p.clip && p.corners[3] == 0.0 && p.corners[2] > 0.0 && c.clip && c.corners[3] > 0.0
        );
        probe.hit_edge(cx, false, false, "left-dt");
        let _ = probe.step(150, cx);
    }
    let patch = Patch::new()
        .set("sidebarWidth", json!(190.0))
        .set("interfaceScale", json!(0.9));
    b.act(
        cx,
        Action::UpdateSettings {
            patch,
            from_sync: false,
        },
    );
    resize_win(b, 1280.0, Some(2.0), cx);
    let (steps, modes): (&[u64], &[(u8, f64)]) = if bar == "toolbar" {
        (&[8, 40, 48, 4, 4, 48], &[(0, 240.0), (1, 200.0)])
    } else {
        (&[8, 12, 1, 29, 30, 12], &[(0, 240.0), (2, 260.0)])
    };
    for &(mode, span) in modes {
        toggle(cx);
        tick(300);
        let _ = probe.pair(tab, cx);
        let p = b
            .handle
            .read_with(cx, |v, _| v.layout.expect("layout").page())
            .expect("open");
        let sz = |v: f32| f64::from((v * crate::scale::current()).max(0.0).trunc());
        set_dt(b, tab, mode, span, (sz(p.w), sz(p.h)));
        toggle(cx);
        for &ms in steps {
            tick(ms);
            let ((pg_clip, pg), (dt_clip, dt)) = probe.pair(tab, cx);
            let ok = match mode {
                0 => {
                    dt[0] == 0.0
                        && dt[1] == 0.0
                        && dt[2] > 0.0
                        && dt[3] > 0.0
                        && pg[2] == 0.0
                        && pg[3] == 0.0
                        && (bar != "sidebar" || (pg[0] > 0.0 && pg[1] > 0.0))
                }
                1 => dt[2] > 0.0 && dt[3] == 0.0 && pg[2] == 0.0 && pg[3] > 0.0,
                _ => pg[1] > 0.0 && pg[2] > 0.0 && pg[0] == 0.0 && pg[3] == 0.0,
            };
            assert!(
                pg_clip && dt_clip && ok,
                "{bar} m={mode} ms={ms}: pg={pg:?} dt={dt:?}"
            );
        }
        tick(300);
        let ((pg_clip, _), (dt_clip, _)) = probe.pair(tab, cx);
        assert!(!pg_clip && !dt_clip, "{bar} m={mode} settled");
    }
    crate::scale::set(1.0);
}

#[gpui::test]
fn side_panel_slide_holds_page_width_and_clips_from_left_across_layouts(cx: &mut TestAppContext) {
    use ardia_state::model::SidebarSide;
    let (_clock, _reset) = (SteppedClock::start(), ResetScale);
    let full_steps = [25, 25, 25, 25, 25, 15, 10, 15];
    let (page_h, dt_h) = (Some(handle_of(0x4500_0100)), Some(handle_of(0x4500_0101)));
    for (layout, side, bar) in [
        (TabLayout::Sidebar, SidebarSide::Left, "toolbar"),
        (TabLayout::Sidebar, SidebarSide::Left, "sidebar"),
        (TabLayout::Sidebar, SidebarSide::Right, "toolbar"),
        (TabLayout::Top, SidebarSide::Left, "toolbar"),
    ] {
        let case = format!("{layout:?} {side:?} {bar}");
        let browser = Browser::open(cx);
        let tab = browser.active();
        let patch = Patch::new().set("sidebarSide", side).set("addressBar", bar);
        setup_layout(&browser, layout, patch, cx);
        browser.host.set_native_views(tab.clone(), page_h, None);
        let targets = [(&tab, "page".to_owned())];
        let mut probe = PanelProbe {
            browser: &browser,
            targets: &targets,
            overlay: None,
        };
        probe.cycle(&full_steps, true, Some(bar == "sidebar"), &case, cx);
        if layout == TabLayout::Sidebar && side == SidebarSide::Left {
            check_devtools_docking(&mut probe, &tab, bar, cx);
        }
        if layout == TabLayout::Top {
            let ld = open_test_dock(&browser, DockEdge::Left, "t.left", 280.0, cx);
            let rd = open_test_dock(&browser, DockEdge::Right, "t.right", 422.0, cx);
            resize_win(&browser, 1018.0, Some(2.0), cx);
            browser.host.set_native_views(tab.clone(), page_h, dt_h);
            set_dt(&browser, &tab, 1, 200.0, (400.0, 728.0));
            assert!(!probe.read(cx)[0].clip);
            browser.host.set_native_views(tab.clone(), page_h, None);
            browser.host.set_devtools_layout(tab.clone(), None);
            resize_win(&browser, 1020.0, None, cx);
            probe.cycle(&full_steps, false, None, "top 1020 rails 280/422 @2x", cx);
            cx.update(|cx| {
                ld.dispose(cx);
                rd.dispose(cx);
            });
            resize_win(&browser, 1151.0, Some(1.5), cx);
            probe.cycle(&full_steps, true, None, "top 1151 @1.5x", cx);
        }
        browser
            .handle
            .update(cx, |_, w, _| w.remove_window())
            .expect("open");
    }
}

#[gpui::test]
fn side_panel_slide_holds_split_panes_at_their_closed_widths(cx: &mut TestAppContext) {
    let (_clock, _reset) = (SteppedClock::start(), ResetScale);
    let steps = [5, 10, 10, 15, 25, 10, 25, 10, 15, 10, 5, 5, 5, 15];
    for (win_w, scale, ui_scale, left_rail) in [
        (1150.0_f32, 2.0_f32, 1.0_f64, None),
        (1152.0, 1.5, 1.0, None),
        (821.0, 2.0, 1.0, Some(480.0)),
        (803.0 * 1.1, 2.0, 1.1, None),
        (1280.0, 2.0, 0.9, None),
    ] {
        let case = format!("w={win_w} scale={scale} ui={ui_scale} rail={left_rail:?}");
        let browser = Browser::open(cx);
        let first = browser.active();
        let second = browser.new_tab(cx, "https://second-side-panel.test/");
        let patch = Patch::new().set("interfaceScale", json!(ui_scale));
        setup_layout(&browser, TabLayout::Top, patch, cx);
        for (i, tab) in [&first, &second].into_iter().enumerate() {
            browser
                .host
                .set_native_views(tab.clone(), Some(handle_of(0x4500_0300 + i * 32)), None);
        }
        let tabs = vec![first.clone(), second.clone()];
        browser.act(
            cx,
            Action::SplitTabs {
                tabs,
                orientation: ardia_state::model::Orientation::Horizontal,
            },
        );
        let dock = left_rail.map(|s| open_test_dock(&browser, DockEdge::Left, "t.split", s, cx));
        resize_win(&browser, win_w, Some(scale), cx);
        let targets = [
            (&first, format!("pane:{first}")),
            (&second, format!("pane:{second}")),
        ];
        PanelProbe {
            browser: &browser,
            targets: &targets,
            overlay: None,
        }
        .cycle(&steps, false, None, &case, cx);
        if let Some(handle) = dock {
            cx.update(|cx| handle.dispose(cx));
        }
        browser
            .handle
            .update(cx, |_, w, _| w.remove_window())
            .expect("open");
    }
}
