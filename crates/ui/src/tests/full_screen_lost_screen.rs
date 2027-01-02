use std::time::{Duration, Instant};

use gpui::{DisplayId, TestAppContext};
use state::TabId;

use crate::tests::support::{Browser, activate, other_window, page_full_screen};
use crate::window::lost_screen::{
    Glance, LANDING_DEBOUNCE, LostScreen, SETTLE, Step, TURN_TIMEOUT, WindowSight,
};

const DESK: u64 = 1;
const LAPTOP: u64 = 2;
const MOMENT: Duration = Duration::from_millis(600);

fn full(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser
        .handle
        .update(cx, |_, window, _| window.is_fullscreen())
        .expect("the window is open")
}

fn pass(cx: &mut TestAppContext, time: Duration) {
    let mut left = time;
    while !left.is_zero() {
        let turn = left.min(Duration::from_millis(250));
        cx.background_executor.advance_clock(turn);
        cx.run_until_parked();
        left -= turn;
    }
}

fn in_full_screen(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    cx.simulate_display_added(DisplayId::new(LAPTOP), None);
    activate(cx, browser.handle.into());
    browser
        .handle
        .update(cx, |_, window, _| window.toggle_fullscreen())
        .expect("the window is open");
    cx.run_until_parked();
    browser.redraw(cx);
    assert!(full(&browser, cx));
    browser
}

fn lose_the_screen(browser: &Browser, cx: &mut TestAppContext) {
    browser.host.set_window_sight(WindowSight::Hidden);
    browser.redraw(cx);
    cx.simulate_display_removed(DisplayId::new(DESK));
    cx.run_until_parked();
}

#[gpui::test]
fn a_full_screen_window_comes_back_after_its_screen_goes(cx: &mut TestAppContext) {
    let browser = in_full_screen(cx);
    lose_the_screen(&browser, cx);
    pass(cx, SETTLE - MOMENT);
    assert!(full(&browser, cx), "macOS gets a moment to show it itself");
    pass(cx, MOMENT * 2);
    assert!(!full(&browser, cx), "only leaving full screen shows it");
    browser.host.set_window_sight(WindowSight::Shown);
    pass(cx, LANDING_DEBOUNCE + MOMENT);
    assert!(full(&browser, cx), "the person had it in full screen");
    pass(cx, Duration::from_secs(30));
    assert!(full(&browser, cx), "once per lost screen");
}

#[gpui::test]
fn macos_gets_time_to_show_the_window_after_waking_up(cx: &mut TestAppContext) {
    let browser = in_full_screen(cx);
    lose_the_screen(&browser, cx);
    browser.host.set_window_sight(WindowSight::Unsure);
    pass(cx, MOMENT);
    browser.host.set_window_sight(WindowSight::Hidden);
    pass(cx, SETTLE);
    assert!(
        full(&browser, cx),
        "the first reliable look starts the wait"
    );
    browser.host.set_window_sight(WindowSight::Shown);
    pass(cx, SETTLE + MOMENT);
    assert!(full(&browser, cx));
}

#[test]
fn every_recovery_phase_starts_timing_again_when_visibility_is_known() {
    let now = Instant::now();
    let look = |sight, full, focused, for_page| Glance {
        sight,
        full,
        focused,
        for_page,
        space_switches: 0,
    };
    let hidden = look(WindowSight::Hidden, true, true, false);
    let unsure = look(WindowSight::Unsure, true, true, false);
    let mut settling = LostScreen::default();
    settling.note(
        Some(DESK),
        look(WindowSight::Shown, true, true, false),
        |_| true,
    );
    assert!(settling.removed(DESK, 0, now));
    let left_at = now + SETTLE;
    let mut leaving = settling.clone();
    assert_eq!(leaving.step(hidden, left_at), Step::Leave);
    let mut page = settling.clone();
    assert_eq!(
        page.step(
            Glance {
                for_page: true,
                ..hidden
            },
            left_at
        ),
        Step::Leave
    );
    let mut landing = leaving.clone();
    assert_eq!(
        landing.step(look(WindowSight::Shown, false, true, false), left_at),
        Step::Wait
    );

    let mut looks = Vec::new();
    for sight in [WindowSight::Shown, WindowSight::Hidden, WindowSight::Unsure] {
        for full in [false, true] {
            for focused in [false, true] {
                for for_page in [false, true] {
                    looks.push(look(sight, full, focused, for_page));
                }
            }
        }
    }
    for (start, at) in [
        (settling, now),
        (leaving, left_at),
        (page, left_at),
        (landing, left_at),
    ] {
        let mut paused = start.clone();
        assert_eq!(paused.step(unsure, at + MOMENT), Step::Wait);
        let wake = at + Duration::from_secs(60);
        for &first in &looks {
            for &second in &looks {
                for delay in [Duration::ZERO, LANDING_DEBOUNCE, SETTLE, TURN_TIMEOUT] {
                    let mut reference = start.clone();
                    let mut resumed = paused.clone();
                    for (look, elapsed) in [(first, Duration::ZERO), (second, delay)] {
                        assert_eq!(
                            resumed.step(look, wake + elapsed),
                            reference.step(look, at + elapsed),
                            "{start:?}, {first:?}, {second:?}, {delay:?}"
                        );
                    }
                }
            }
        }
    }
}

#[gpui::test]
fn a_window_macos_shows_by_itself_stays_as_it_is(cx: &mut TestAppContext) {
    let browser = in_full_screen(cx);
    lose_the_screen(&browser, cx);
    pass(cx, MOMENT);
    browser.host.set_window_sight(WindowSight::Shown);
    for _ in 0..40 {
        pass(cx, MOMENT);
        assert!(full(&browser, cx));
    }
}

#[gpui::test]
fn a_window_the_person_switched_away_from_stays_as_it_is(cx: &mut TestAppContext) {
    let browser = in_full_screen(cx);
    browser.host.switch_space(WindowSight::Hidden);
    cx.run_until_parked();
    browser.redraw(cx);
    lose_the_screen(&browser, cx);
    for _ in 0..40 {
        pass(cx, MOMENT);
        assert!(full(&browser, cx));
    }
}

#[gpui::test]
fn a_space_switch_that_leaves_the_window_in_view_changes_nothing(cx: &mut TestAppContext) {
    let browser = in_full_screen(cx);
    browser.host.switch_space(WindowSight::Shown);
    cx.run_until_parked();
    lose_the_screen(&browser, cx);
    pass(cx, SETTLE + MOMENT);
    assert!(
        !full(&browser, cx),
        "the window was in view until its screen went"
    );
}

#[gpui::test]
fn another_screen_going_away_changes_nothing(cx: &mut TestAppContext) {
    let browser = in_full_screen(cx);
    browser.host.set_window_sight(WindowSight::Hidden);
    cx.simulate_display_removed(DisplayId::new(LAPTOP));
    for _ in 0..40 {
        pass(cx, MOMENT);
        assert!(full(&browser, cx));
    }
}

#[gpui::test]
fn a_screen_plugged_back_in_stops_it(cx: &mut TestAppContext) {
    let browser = in_full_screen(cx);
    lose_the_screen(&browser, cx);
    pass(cx, MOMENT);
    cx.simulate_display_added(DisplayId::new(DESK), None);
    for _ in 0..40 {
        pass(cx, MOMENT);
        assert!(full(&browser, cx));
    }
}

#[gpui::test]
fn a_window_without_the_keyboard_only_comes_into_view(cx: &mut TestAppContext) {
    let browser = in_full_screen(cx);
    let other = other_window(cx);
    activate(cx, other);
    lose_the_screen(&browser, cx);
    pass(cx, SETTLE + MOMENT);
    assert!(!full(&browser, cx));
    browser.host.set_window_sight(WindowSight::Shown);
    pass(cx, Duration::from_secs(30));
    assert!(
        !full(&browser, cx),
        "going back in would take the person along"
    );
}

#[gpui::test]
fn a_screen_going_away_asks_nothing_about_a_window_outside_full_screen(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    cx.simulate_display_added(DisplayId::new(LAPTOP), None);
    activate(cx, browser.handle.into());
    browser.redraw(cx);
    let before = browser.host.window_sights_asked();
    for display in [DESK, LAPTOP] {
        cx.simulate_display_removed(DisplayId::new(display));
        cx.run_until_parked();
    }
    assert_eq!(browser.host.window_sights_asked(), before);
}

#[gpui::test]
fn full_screen_asks_once_until_the_space_changes(cx: &mut TestAppContext) {
    let browser = in_full_screen(cx);
    let before = browser.host.window_sights_asked();
    assert!(before > 0, "the first look is needed");
    for _ in 0..20 {
        browser.redraw(cx);
    }
    assert_eq!(browser.host.window_sights_asked(), before);
    browser.host.switch_space(WindowSight::Shown);
    cx.run_until_parked();
    browser.redraw(cx);
    assert_eq!(browser.host.window_sights_asked(), before + 1);
}

fn page_took_the_window(cx: &mut TestAppContext) -> (Browser, TabId) {
    let browser = Browser::open(cx);
    cx.simulate_display_added(DisplayId::new(LAPTOP), None);
    activate(cx, browser.handle.into());
    let tab = browser.active();
    page_full_screen(&browser, cx, &tab, true);
    assert!(full(&browser, cx));
    (browser, tab)
}

fn comes_back_as_a_normal_window(browser: &Browser, cx: &mut TestAppContext) {
    pass(cx, SETTLE + MOMENT);
    assert!(!full(browser, cx));
    browser.host.set_window_sight(WindowSight::Shown);
    browser.redraw(cx);
    pass(cx, Duration::from_secs(30));
    browser.redraw(cx);
    assert!(!full(browser, cx), "only the page wanted full screen");
}

#[gpui::test]
fn a_page_still_in_full_screen_only_brings_its_window_into_view(cx: &mut TestAppContext) {
    let (browser, _) = page_took_the_window(cx);
    lose_the_screen(&browser, cx);
    comes_back_as_a_normal_window(&browser, cx);
}

#[gpui::test]
fn a_page_that_left_for_picture_in_picture_only_brings_its_window_into_view(
    cx: &mut TestAppContext,
) {
    let (browser, tab) = page_took_the_window(cx);
    lose_the_screen(&browser, cx);
    page_full_screen(&browser, cx, &tab, false);
    assert!(full(&browser, cx), "an unseen window can't leave by itself");
    comes_back_as_a_normal_window(&browser, cx);
}
