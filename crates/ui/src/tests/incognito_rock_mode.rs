use gpui::{AppContext as _, TestAppContext, px, size};
use state::windows::WindowKind;

use super::motion_check::visual;
use super::support::{Browser, SteppedClock, setting};
use crate::ntp::incognito_eyes::REST;

const EYES: &str = "ntp-incognito-eyes";
const LOGO: &str = "ntp-mark";
const ICON: &str = "ntp-incognito-icon";

fn page(cx: &mut TestAppContext, kind: WindowKind, rocks: bool) -> Browser {
    let browser = Browser::open_kind(cx, kind, |_| {});
    setting(&browser, cx, "incognitoRockMode", rocks);
    browser.keys(cx, "cmd-t");
    browser.redraw(cx);
    browser
}

#[gpui::test]
fn rock_mode_swaps_the_incognito_logo_for_the_eyes_and_moves_nothing_else(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = page(cx, WindowKind::Incognito, false);
    let logo = browser.bounds(cx, LOGO).expect("the logo");
    let bar = browser.bounds(cx, "command-panel");
    let title = browser
        .bounds(cx, "ntp-incognito-title")
        .expect("the title");
    assert!(browser.bounds(cx, ICON).is_some());
    assert!(browser.bounds(cx, EYES).is_none());

    setting(&browser, cx, "incognitoRockMode", true);
    browser.redraw(cx);
    assert_eq!(browser.bounds(cx, EYES), Some(logo));
    assert_eq!(browser.bounds(cx, "command-panel"), bar);
    let rocked = browser
        .bounds(cx, "ntp-incognito-title")
        .expect("the title");
    assert_eq!(rocked.top(), title.top());
    assert!(browser.bounds(cx, LOGO).is_none());
    assert!(browser.bounds(cx, ICON).is_none());

    setting(&browser, cx, "incognitoRockMode", false);
    browser.redraw(cx);
    assert_eq!(browser.bounds(cx, LOGO), Some(logo));
    assert!(browser.bounds(cx, EYES).is_none());
}

#[gpui::test]
fn rock_mode_leaves_other_windows_alone(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = page(cx, WindowKind::Main, true);
    assert!(browser.bounds(cx, LOGO).is_some());
    assert!(browser.bounds(cx, EYES).is_none());
}

#[gpui::test]
fn a_window_too_short_for_a_readable_brow_keeps_the_page_it_has_without_rock_mode(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = page(cx, WindowKind::Incognito, true);
    let mut fitted = Vec::new();
    for height in (240..=480).step_by(10) {
        visual(&browser, cx).simulate_resize(size(px(800.), px(height as f32)));
        browser.redraw(cx);
        let eyes = browser.bounds(cx, EYES).is_some();
        assert_eq!(browser.bounds(cx, ICON).is_none(), eyes, "{height}");
        assert!(!(eyes && browser.bounds(cx, LOGO).is_some()), "{height}");
        assert!(
            browser.bounds(cx, "ntp-incognito-title").is_some(),
            "{height}"
        );
        fitted.push(eyes);
    }
    assert!(!fitted[0] && fitted[fitted.len() - 1]);
    assert!(fitted.is_sorted(), "{fitted:?}");
    assert!(browser.bounds(cx, EYES).is_some());
}

fn drawing_asks_for_another_frame(browser: &Browser, cx: &mut TestAppContext) -> bool {
    cx.update_window(browser.handle.into(), |_, window, cx| {
        let queued = window.pending_frame_demand().next_frame_callbacks;
        window.refresh();
        window.draw(cx).clear(cx);
        window.pending_frame_demand().next_frame_callbacks > queued
    })
    .expect("the window draws")
}

#[gpui::test]
fn the_eyes_stop_asking_for_frames_once_the_brow_is_up(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = page(cx, WindowKind::Incognito, true);
    assert!(drawing_asks_for_another_frame(&browser, cx));
    crate::sidebar::motion_clock::advance(std::time::Duration::from_secs_f64(REST));
    browser.redraw(cx);
    assert!(!drawing_asks_for_another_frame(&browser, cx));
    assert!(browser.bounds(cx, EYES).is_some());
}
