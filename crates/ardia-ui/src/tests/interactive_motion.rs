use ardia_state::{Action, ProfileId};
use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext, point, px};

use super::support::{Browser, SteppedClock};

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
struct SidePanelPageFrame {
    layout_width: f32,
    left: f32,
    right: f32,
    shown_left: f32,
    shown_right: f32,
    shown_width: f32,
    visible_left: f32,
    visible_right: f32,
    round_visible_clip: bool,
    bottom_left_radius: f32,
    bottom_right_radius: f32,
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

fn open_test_dock(
    browser: &Browser,
    edge: ardia_state::docks::DockEdge,
    id: &'static str,
    size: f32,
    cx: &mut TestAppContext,
) -> crate::chrome_slots::SlotHandle {
    let handle = cx.update(|cx| {
        crate::chrome_slots::register_dock_panel(
            edge,
            crate::chrome_slots::DockPanel {
                id: id.into(),
                title: id.into(),
                owner: "plugin:test".into(),
                view: cx.new(|_| BlankDock).into(),
            },
            cx,
        )
    });
    browser.act(
        cx,
        Action::Dock {
            window: browser.window.clone(),
            op: ardia_state::docks::DockOp::Resize { edge, size },
        },
    );
    handle
}

fn read_native_page_frames(
    browser: &Browser,
    targets: &[(&ardia_state::TabId, String)],
    cx: &mut TestAppContext,
) -> Vec<SidePanelPageFrame> {
    browser.redraw(cx);
    let ids: Vec<_> = browser
        .handle
        .read_with(cx, |view, cx| {
            targets
                .iter()
                .map(|(tab, _)| {
                    view.natives
                        .view_of(tab, browser.handle.window_id(), cx)
                        .expect("native page")
                        .id()
                })
                .collect()
        })
        .expect("open");
    browser
        .handle
        .update(cx, |_, window, _| {
            let scale = window.scale_factor();
            let snap = |value: gpui::Pixels| {
                let scaled = f32::from(value) * scale;
                (scaled.abs() - 0.5).ceil().copysign(scaled)
            };
            let scene = window.rendered_scene().flatten_groups();
            ids.into_iter()
                .zip(targets)
                .map(|(id, (_, selector))| {
                    let visible = window
                        .debug_bounds(selector.as_str())
                        .unwrap_or_else(|| panic!("missing visible bounds for {selector}"));
                    let page = scene
                        .attached_native_views()
                        .find(|view| view.id == id)
                        .expect("painted native page");
                    let shown = page.bounds.intersect(&page.content_mask.bounds);
                    SidePanelPageFrame {
                        layout_width: page.layout_size.width.0,
                        left: page.bounds.origin.x.0,
                        right: page.bounds.origin.x.0 + page.bounds.size.width.0,
                        shown_left: shown.origin.x.0,
                        shown_right: shown.origin.x.0 + shown.size.width.0,
                        shown_width: shown.size.width.0,
                        visible_left: snap(visible.left()),
                        visible_right: snap(visible.right()),
                        round_visible_clip: page.round_visible_clip,
                        bottom_left_radius: page.hole_corner_radii.bottom_left.0,
                        bottom_right_radius: page.hole_corner_radii.bottom_right.0,
                    }
                })
                .collect()
        })
        .expect("open")
}

fn set_test_side_panel(browser: &Browser, open: bool, handle: usize) {
    browser.host.set_side_panel(
        browser.window.clone(),
        open.then(|| crate::host_data::SidePanelView {
            extension_id: "reading-notes".into(),
            title: "Reading Notes".into(),
            icon: None,
            view: Some(super::support::handle_of(handle)),
        }),
    );
}

fn panel_widths(frames: impl IntoIterator<Item = SidePanelPageFrame>) -> Vec<f32> {
    let mut widths: Vec<f32> = frames.into_iter().map(|frame| frame.layout_width).collect();
    widths.dedup();
    widths
}

fn assert_visible_bounds(frame: SidePanelPageFrame, case: &str) {
    assert!(
        frame.left <= frame.visible_left && frame.right >= frame.visible_right,
        "{case}: blank band against visible pane: {frame:?}"
    );
    assert_eq!(
        (frame.shown_left, frame.shown_right),
        (frame.visible_left, frame.visible_right),
        "{case}: clipped bounds diverged from visible pane: {frame:?}"
    );
    if frame.shown_width < frame.layout_width - 0.5 {
        assert!(frame.round_visible_clip, "{case}: {frame:?}");
    }
}

fn assert_panel_frames(frames: &[SidePanelPageFrame], closed: SidePanelPageFrame, case: &str) {
    for &frame in frames {
        assert_eq!(frame.left, closed.left, "{case}: shifted left: {frame:?}");
        assert_visible_bounds(frame, case);
    }
}

#[gpui::test]
fn side_panel_slide_holds_page_width_and_clips_from_left_across_layouts(cx: &mut TestAppContext) {
    use crate::sidebar::motion_clock;
    use ardia_state::TabId;
    use ardia_state::docks::DockEdge;
    use ardia_state::model::{SidebarSide, TabLayout};
    use ardia_state::settings::SettingsPatch;
    use std::time::Duration;

    let _clock = SteppedClock::start();
    for (tab_layout, side, address_bar) in [
        (TabLayout::Sidebar, SidebarSide::Left, "toolbar"),
        (TabLayout::Sidebar, SidebarSide::Left, "sidebar"),
        (TabLayout::Sidebar, SidebarSide::Right, "toolbar"),
        (TabLayout::Top, SidebarSide::Left, "toolbar"),
    ] {
        let case = format!("{tab_layout:?} {side:?} {address_bar}");
        let browser = Browser::open(cx);
        let tab = browser.active();
        let patch = |cx: &mut TestAppContext, patch: SettingsPatch| {
            browser.act(
                cx,
                Action::UpdateSettings {
                    patch,
                    from_sync: false,
                },
            );
        };
        browser.act(
            cx,
            Action::SetTabLayout {
                window: Some(browser.window.clone()),
                layout: tab_layout,
            },
        );
        patch(
            cx,
            SettingsPatch::new()
                .set("sidebarSide", side)
                .set("addressBar", address_bar),
        );
        browser.host.set_native_views(
            tab.clone(),
            Some(super::support::handle_of(0x4500_0100)),
            None,
        );

        let target = [(&tab, "page".to_owned())];
        let frame = |cx: &mut TestAppContext| read_native_page_frames(&browser, &target, cx)[0];
        let step_slide = |cx: &mut TestAppContext, steps: &[u64]| -> Vec<SidePanelPageFrame> {
            let mut frames = vec![frame(cx)];
            for &ms in steps {
                motion_clock::advance(Duration::from_millis(ms));
                frames.push(frame(cx));
            }
            frames
        };
        let hits = |cx: &TestAppContext, x, y| {
            cx.hit_test_native_view(browser.handle.into(), point(x, y))
                .is_some()
        };

        let closed = frame(cx);
        assert_eq!(
            (closed.layout_width, closed.left),
            (closed.shown_width, closed.shown_left)
        );
        assert!(!closed.round_visible_clip, "{case}");

        let full_steps = [25, 25, 25, 25, 25, 15, 10, 15];
        set_test_side_panel(&browser, true, 0x4500_0200);
        let open_frames = step_slide(cx, &full_steps);
        let open = *open_frames.last().expect("open frames");
        assert!(
            open.layout_width < closed.layout_width && !open.round_visible_clip,
            "{case}"
        );
        assert_eq!(
            (open.layout_width, open.left),
            (open.shown_width, closed.left),
            "{case}"
        );
        assert_eq!(
            panel_widths(std::iter::once(closed).chain(open_frames.iter().copied())),
            vec![closed.layout_width, open.layout_width],
            "{case}: open: {open_frames:?}"
        );
        assert!(
            open_frames
                .iter()
                .any(|f| f.shown_width < f.layout_width - 1.0),
            "{case}"
        );
        assert_panel_frames(&open_frames, closed, &case);
        assert!(
            browser
                .handle
                .read_with(cx, |view, cx| {
                    view.popup_natives
                        .view_of(
                            &TabId::new("extension-side-panel"),
                            browser.handle.window_id(),
                            cx,
                        )
                        .is_some()
                })
                .expect("open"),
            "{case}: settled side panel body did not attach"
        );

        patch(
            cx,
            SettingsPatch::new().set("extensionSidePanelWidth", serde_json::json!(440.0)),
        );
        let widened = frame(cx);
        assert!(
            widened.layout_width == widened.shown_width && widened.layout_width < open.layout_width
        );
        patch(
            cx,
            SettingsPatch::new().set("extensionSidePanelWidth", serde_json::json!(360.0)),
        );
        assert_eq!(frame(cx), open, "{case}");

        set_test_side_panel(&browser, false, 0x4500_0200);
        let mut reverse_close = step_slide(cx, &[25, 25]);
        let mid_close = *reverse_close.last().expect("mid close");
        assert_eq!(mid_close.layout_width, closed.layout_width, "{case}");
        assert!(mid_close.shown_width < closed.layout_width - 1.0 && mid_close.round_visible_clip);
        let page = browser.bounds(cx, "page").expect("page");
        assert!(!hits(cx, page.right() + px(5.0), page.center().y), "{case}");
        assert!(hits(cx, page.right() - px(5.0), page.center().y), "{case}");
        assert!(
            !hits(cx, page.right() - px(1.0), page.bottom() - px(1.0)),
            "{case}"
        );
        if address_bar == "sidebar" {
            assert!(
                !hits(cx, page.right() - px(1.0), page.top() + px(1.0)),
                "{case}"
            );
        }
        set_test_side_panel(&browser, true, 0x4500_0200);
        reverse_close.extend(step_slide(cx, &full_steps));
        assert_panel_frames(&reverse_close, closed, &case);
        assert_eq!(
            panel_widths(std::iter::once(open).chain(reverse_close.iter().copied())),
            vec![open.layout_width, closed.layout_width, open.layout_width],
            "{case}: reverse-close"
        );
        assert_eq!(*reverse_close.last().expect("settled"), open, "{case}");

        set_test_side_panel(&browser, false, 0x4500_0200);
        let close_frames = step_slide(cx, &full_steps);
        assert_panel_frames(&close_frames, closed, &case);
        assert_eq!(
            panel_widths(std::iter::once(open).chain(close_frames.iter().copied())),
            vec![open.layout_width, closed.layout_width],
            "{case}: close"
        );
        assert_eq!(*close_frames.last().expect("closed"), closed, "{case}");

        set_test_side_panel(&browser, true, 0x4500_0200);
        let mut reverse_open = step_slide(cx, &[25, 25]);
        assert!(reverse_open.last().expect("mid open").shown_width < closed.layout_width - 1.0);
        set_test_side_panel(&browser, false, 0x4500_0200);
        reverse_open.extend(step_slide(cx, &full_steps));
        assert_panel_frames(&reverse_open, closed, &case);
        assert_eq!(
            panel_widths(reverse_open.iter().copied()),
            vec![closed.layout_width],
            "{case}"
        );
        assert_eq!(*reverse_open.last().expect("closed"), closed, "{case}");

        if tab_layout == TabLayout::Sidebar && side == SidebarSide::Left && address_bar == "toolbar"
        {
            let full_page = browser.bounds(cx, "page").expect("page");
            let w = f64::from(f32::from(full_page.size.width));
            let h = f64::from(f32::from(full_page.size.height));
            browser.host.set_native_views(
                tab.clone(),
                Some(super::support::handle_of(0x4500_0100)),
                Some(super::support::handle_of(0x4500_0101)),
            );
            browser.host.set_devtools_layout(
                tab.clone(),
                Some(ardia_engine::DevToolsLayout {
                    page: ardia_engine::Rect::new(0.0, 0.0, w - 200.0, h),
                    devtools: ardia_engine::Rect::new(w - 200.0, 0.0, 200.0, h),
                }),
            );
            set_test_side_panel(&browser, true, 0x4500_0200);
            let partial = *step_slide(cx, &[10]).last().expect("partial dt");
            assert!(partial.round_visible_clip && partial.bottom_right_radius == 0.0);
            motion_clock::advance(Duration::from_millis(65));
            let clipped_dt = frame(cx);
            assert!(clipped_dt.round_visible_clip && clipped_dt.bottom_right_radius > 0.0);
            let vis = browser.bounds(cx, "page").expect("page");
            assert!(!hits(cx, vis.right() + px(5.0), vis.center().y));
            assert!(hits(cx, vis.right() - px(5.0), vis.center().y));
            assert!(!hits(cx, vis.right() - px(1.0), vis.bottom() - px(1.0)));
            motion_clock::advance(Duration::from_millis(100));
            let _ = frame(cx);
            set_test_side_panel(&browser, false, 0x4500_0200);
            let _ = step_slide(cx, &[160]);

            browser
                .host
                .set_resize_ack_latency(tab.clone(), Some(Duration::from_millis(450)));
            browser.act(
                cx,
                Action::ToggleSidebar {
                    window: browser.window.clone(),
                },
            );
            let _ = frame(cx);
            motion_clock::advance(Duration::from_millis(300));
            let _ = frame(cx);
            let undocked = browser.bounds(cx, "page").expect("undocked page");
            let uw = f64::from(f32::from(undocked.size.width));
            let uh = f64::from(f32::from(undocked.size.height));
            browser.host.set_devtools_layout(
                tab.clone(),
                Some(ardia_engine::DevToolsLayout {
                    devtools: ardia_engine::Rect::new(0.0, 0.0, 120.0, uh),
                    page: ardia_engine::Rect::new(120.0, 0.0, uw - 120.0, uh),
                }),
            );
            browser.act(
                cx,
                Action::ToggleSidebar {
                    window: browser.window.clone(),
                },
            );
            let _ = frame(cx);
            motion_clock::advance(Duration::from_millis(40));
            let partial_left = frame(cx);
            assert!(partial_left.round_visible_clip && partial_left.bottom_left_radius == 0.0);
            motion_clock::advance(Duration::from_millis(110));
            let clipped_left = frame(cx);
            assert!(clipped_left.round_visible_clip && clipped_left.bottom_left_radius > 0.0);
            let vis = browser.bounds(cx, "page").expect("page");
            assert!(!hits(cx, vis.left() - px(5.0), vis.center().y));
            assert!(hits(cx, vis.left() + px(5.0), vis.center().y));
            assert!(!hits(cx, vis.left() + px(1.0), vis.bottom() - px(1.0)));
            motion_clock::advance(Duration::from_millis(150));
            let _ = frame(cx);
        }

        if tab_layout == TabLayout::Top {
            let left_dock = open_test_dock(&browser, DockEdge::Left, "t.left", 280.0, cx);
            let right_dock = open_test_dock(&browser, DockEdge::Right, "t.right", 422.0, cx);
            cx.simulate_window_resize(browser.handle.into(), gpui::size(px(1018.0), px(820.0)));
            cx.simulate_window_scale_factor_change(browser.handle.into(), 2.0);
            browser.host.set_native_views(
                tab.clone(),
                Some(super::support::handle_of(0x4500_0100)),
                Some(super::support::handle_of(0x4500_0101)),
            );
            browser.host.set_devtools_layout(
                tab.clone(),
                Some(ardia_engine::DevToolsLayout {
                    page: ardia_engine::Rect::new(0.0, 0.0, 200.0, 728.0),
                    devtools: ardia_engine::Rect::new(200.0, 0.0, 200.0, 728.0),
                }),
            );
            assert!(!frame(cx).round_visible_clip);
            browser.host.set_native_views(
                tab.clone(),
                Some(super::support::handle_of(0x4500_0100)),
                None,
            );
            browser.host.set_devtools_layout(tab.clone(), None);
            let check_single = |cx: &mut TestAppContext, label: &str, fixed_left: bool| {
                let c0 = frame(cx);
                set_test_side_panel(&browser, true, 0x4500_0200);
                let of = step_slide(cx, &full_steps);
                let o0 = *of.last().expect("open");
                assert!(o0.layout_width < c0.layout_width, "{label}");
                assert_eq!(
                    panel_widths(std::iter::once(c0).chain(of.iter().copied())),
                    vec![c0.layout_width, o0.layout_width],
                    "{label} open"
                );
                set_test_side_panel(&browser, false, 0x4500_0200);
                let cf = step_slide(cx, &full_steps);
                assert_eq!(
                    panel_widths(std::iter::once(o0).chain(cf.iter().copied())),
                    vec![o0.layout_width, c0.layout_width],
                    "{label} close"
                );
                set_test_side_panel(&browser, true, 0x4500_0200);
                let mut ro = step_slide(cx, &[25, 25]);
                set_test_side_panel(&browser, false, 0x4500_0200);
                ro.extend(step_slide(cx, &full_steps));
                assert_eq!(
                    panel_widths(ro.iter().copied()),
                    vec![c0.layout_width],
                    "{label} rev"
                );
                for &f in of.iter().chain(&cf).chain(&ro) {
                    if fixed_left {
                        assert_eq!(f.left, c0.left, "{label}");
                    }
                    assert_visible_bounds(f, label);
                }
            };
            cx.simulate_window_resize(browser.handle.into(), gpui::size(px(1020.0), px(820.0)));
            check_single(cx, "top 1020 rails 280/422 @2x", false);
            cx.update(|cx| {
                left_dock.dispose(cx);
                right_dock.dispose(cx);
            });
            cx.simulate_window_resize(browser.handle.into(), gpui::size(px(1151.0), px(820.0)));
            cx.simulate_window_scale_factor_change(browser.handle.into(), 1.5);
            check_single(cx, "top 1151 @1.5x", true);
        }

        browser
            .handle
            .update(cx, |_, window, _| window.remove_window())
            .expect("open");
    }
}

#[gpui::test]
fn side_panel_slide_holds_split_panes_at_their_closed_widths(cx: &mut TestAppContext) {
    use crate::sidebar::motion_clock;
    use ardia_state::docks::DockEdge;
    use ardia_state::model::{Orientation, TabLayout};
    use std::time::Duration;

    let _clock = SteppedClock::start();
    struct ResetScale;
    impl Drop for ResetScale {
        fn drop(&mut self) {
            crate::scale::set(1.0);
        }
    }
    let _reset_scale = ResetScale;
    for (win_w, scale, ui_scale, left_rail) in [
        (1150.0_f32, 2.0_f32, 1.0_f64, None),
        (1152.0, 1.5, 1.0, None),
        (821.0, 2.0, 1.0, Some(480.0)),
        (803.0, 2.0, 1.1, None),
    ] {
        let case = format!("w={win_w} scale={scale} ui={ui_scale} rail={left_rail:?}");
        let browser = Browser::open(cx);
        let first = browser.active();
        let second = browser.new_tab(cx, "https://second-side-panel.test/");
        browser.act(
            cx,
            Action::SetTabLayout {
                window: Some(browser.window.clone()),
                layout: TabLayout::Top,
            },
        );
        if (ui_scale - 1.0).abs() > 1e-4 {
            browser.act(
                cx,
                Action::UpdateSettings {
                    patch: ardia_state::settings::SettingsPatch::new()
                        .set("interfaceScale", serde_json::json!(ui_scale)),
                    from_sync: false,
                },
            );
        }
        for (index, tab) in [&first, &second].into_iter().enumerate() {
            browser.host.set_native_views(
                tab.clone(),
                Some(super::support::handle_of(0x4500_0300 + index * 32)),
                None,
            );
        }
        browser.act(
            cx,
            Action::SplitTabs {
                tabs: vec![first.clone(), second.clone()],
                orientation: Orientation::Horizontal,
            },
        );
        let dock_handle =
            left_rail.map(|size| open_test_dock(&browser, DockEdge::Left, "t.split", size, cx));
        cx.simulate_window_resize(
            browser.handle.into(),
            gpui::size(px(win_w * ui_scale as f32), px(820.0)),
        );
        cx.simulate_window_scale_factor_change(browser.handle.into(), scale);

        let targets = [
            (&first, format!("pane:{first}")),
            (&second, format!("pane:{second}")),
        ];
        let capture = |cx: &mut TestAppContext| {
            let frames = read_native_page_frames(&browser, &targets, cx);
            (frames[0], frames[1])
        };
        let step = |cx: &mut TestAppContext, deltas: &[u64]| {
            let mut frames = vec![capture(cx)];
            for &ms in deltas {
                motion_clock::advance(Duration::from_millis(ms));
                frames.push(capture(cx));
            }
            frames
        };
        let check_pair = |head: Option<(SidePanelPageFrame, SidePanelPageFrame)>,
                          frames: &[(SidePanelPageFrame, SidePanelPageFrame)],
                          expect: &[(f32, f32)],
                          label: &str| {
            let iter = || head.into_iter().chain(frames.iter().copied());
            assert_eq!(
                panel_widths(iter().map(|p| p.0)),
                expect.iter().map(|p| p.0).collect::<Vec<_>>(),
                "{case} left {label}"
            );
            assert_eq!(
                panel_widths(iter().map(|p| p.1)),
                expect.iter().map(|p| p.1).collect::<Vec<_>>(),
                "{case} right {label}"
            );
        };

        let near_settle = [25, 25, 25, 25, 25, 10, 5, 5, 5, 10];
        let closed = capture(cx);
        let cw = (closed.0.layout_width, closed.1.layout_width);

        set_test_side_panel(&browser, true, 0x4500_0400);
        let open_frames = step(cx, &near_settle);
        let open = *open_frames.last().expect("open split frames");
        let ow = (open.0.layout_width, open.1.layout_width);
        assert!(ow.0 < cw.0 && ow.1 < cw.1, "{case}");
        check_pair(Some(closed), &open_frames, &[cw, ow], "open");

        set_test_side_panel(&browser, false, 0x4500_0400);
        let mut reverse_close = step(cx, &[25, 25]);
        set_test_side_panel(&browser, true, 0x4500_0400);
        reverse_close.extend(step(cx, &near_settle));
        check_pair(Some(open), &reverse_close, &[ow, cw, ow], "reverse-close");

        set_test_side_panel(&browser, false, 0x4500_0400);
        let close_frames = step(cx, &near_settle);
        check_pair(Some(open), &close_frames, &[ow, cw], "close");
        assert_eq!(
            *close_frames.last().expect("closed split"),
            closed,
            "{case}"
        );

        set_test_side_panel(&browser, true, 0x4500_0400);
        let mut reverse_open = step(cx, &[25, 25]);
        set_test_side_panel(&browser, false, 0x4500_0400);
        reverse_open.extend(step(cx, &near_settle));
        check_pair(None, &reverse_open, &[cw], "reverse-open");
        assert_eq!(
            *reverse_open.last().expect("closed split"),
            closed,
            "{case}"
        );

        for &(left_pane, right_pane) in open_frames
            .iter()
            .chain(&reverse_close)
            .chain(&close_frames)
            .chain(&reverse_open)
        {
            assert_visible_bounds(left_pane, &case);
            assert_visible_bounds(right_pane, &case);
        }
        if let Some(handle) = dock_handle {
            cx.update(|cx| {
                handle.dispose(cx);
            });
        }
        if (ui_scale - 1.0).abs() > 1e-4 {
            crate::scale::set(1.0);
        }
        browser
            .handle
            .update(cx, |_, window, _| window.remove_window())
            .expect("open");
    }
}
