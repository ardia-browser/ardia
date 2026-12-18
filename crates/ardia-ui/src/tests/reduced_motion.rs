use ardia_state::Action;
use gpui::TestAppContext;

use super::support::Browser;
use crate::sidebar::{list_motion, motion_clock};

fn move_to_top(browser: &Browser, cx: &mut TestAppContext, tab: &ardia_state::TabId) {
    browser.act(
        cx,
        Action::MoveTab {
            tab: tab.clone(),
            window: browser.window.clone(),
            index: 0,
        },
    );
    browser.redraw(cx);
    browser.redraw(cx);
}

#[gpui::test]
fn reduced_motion_moves_sidebar_rows_without_sliding_them(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tabs: Vec<_> = ["https://a.test/", "https://b.test/", "https://c.test/"]
        .into_iter()
        .map(|url| browser.new_tab(cx, url))
        .collect();
    motion_clock::step_by_hand();
    browser.settle_rows(cx);
    move_to_top(&browser, cx, &tabs[2]);
    let window = browser.window.as_str().to_owned();
    let slid = list_motion::in_motion(&window);
    cx.update(|cx| cx.set_reduce_motion(true));
    browser.redraw(cx);
    let stopped_mid_slide = !list_motion::in_motion(&window);
    browser.settle_rows(cx);
    move_to_top(&browser, cx, &tabs[1]);
    let slid_reduced = list_motion::in_motion(&window);
    motion_clock::run_freely();
    assert!(slid, "rows slide to their new place with motion on");
    assert!(
        stopped_mid_slide,
        "turning Reduce Motion on stops a slide already running"
    );
    assert!(
        !slid_reduced,
        "with Reduce Motion on, rows jump to their new place as in the old app"
    );
}

#[gpui::test]
fn reduced_motion_is_noted_for_renders_without_an_app_context(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    browser.redraw(cx);
    assert!(motion_clock::still());
    cx.update(|cx| cx.set_reduce_motion(false));
    browser.redraw(cx);
    assert!(!motion_clock::still());
}

#[gpui::test]
fn reduced_motion_shows_a_toast_in_its_slot_at_once(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    browser.redraw(cx);
    browser.keys(cx, "shift-cmd-c");
    browser.redraw(cx);
    let slot = browser
        .bounds(cx, "toast-slot:0")
        .expect("the toast's slot");
    let card = browser.bounds(cx, "toast").expect("the toast");
    cx.update(|cx| cx.set_reduce_motion(false));
    assert_eq!(
        card.origin, slot.origin,
        "with Reduce Motion the toast doesn't drop in: it is in its slot on its first frame"
    );
}

#[gpui::test]
fn reduced_motion_opens_find_bar_at_resting_position_and_never_replays_when_turned_off(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    browser.redraw(cx);
    assert!(motion_clock::still());
    browser.keys(cx, "cmd-f");
    browser.redraw(cx);
    let first_frame = browser
        .bounds(cx, "find-bar")
        .expect("find bar appears immediately with Reduce Motion enabled");
    cx.update(|cx| cx.set_reduce_motion(false));
    browser.redraw(cx);
    let after_toggle = browser
        .bounds(cx, "find-bar")
        .expect("find bar remains open when Reduce Motion is turned off");
    assert_eq!(
        first_frame.origin.y, after_toggle.origin.y,
        "find bar starts at its resting top under Reduce Motion and does not replay its entrance when Reduce Motion is turned off"
    );
}

fn with_second_profile(browser: &Browser, cx: &mut TestAppContext) {
    browser.new_tab(cx, "https://home.test/");
    browser.act(
        cx,
        Action::CreateProfile {
            name: "Work".into(),
            color: Some(ardia_theme::ProfileColor::Green),
            icon: None,
        },
    );
    browser.redraw(cx);
}

fn swipe_event(
    at: gpui::Point<gpui::Pixels>,
    dx: f32,
    phase: gpui::ScrollPhase,
) -> gpui::ScrollEvent {
    gpui::ScrollEvent {
        position: at,
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(dx), gpui::px(0.))),
        gesture_phase: phase,
        ..gpui::ScrollEvent::default()
    }
}

#[gpui::test]
fn reduced_motion_lands_a_space_swipe_at_rest_in_one_frame(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    with_second_profile(&browser, cx);
    let home = browser
        .state()
        .window(browser.window.as_str())
        .expect("window")
        .profile_id
        .clone();
    cx.update(|cx| cx.set_reduce_motion(true));
    browser.redraw(cx);
    let at = browser.bounds(cx, "sidebar").expect("the sidebar").center();
    let mut visual = gpui::VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, gpui::Modifiers::none());
    visual.simulate_event(swipe_event(at, 0.0, gpui::ScrollPhase::Began));
    for _ in 0..8 {
        visual.simulate_event(swipe_event(at, -40.0, gpui::ScrollPhase::Changed));
    }
    visual.simulate_event(swipe_event(at, 0.0, gpui::ScrollPhase::Ended));
    let window = browser.window.as_str().to_owned();
    let (animating, position) = crate::sidebar::pager::with_pager(&window, |pager| {
        (pager.animating(), pager.position(motion_clock::now()))
    });
    visual.run_until_parked();
    browser.redraw(cx);
    let switched = browser
        .state()
        .window(browser.window.as_str())
        .expect("window")
        .profile_id
        .clone();
    cx.update(|cx| cx.set_reduce_motion(false));
    assert_ne!(switched, home, "the swipe pages to the next space");
    assert!(
        !animating,
        "with Reduce Motion the pager does not settle over several frames"
    );
    assert_eq!(
        position, 1.0,
        "the page is at rest the moment the swipe lands"
    );
}
