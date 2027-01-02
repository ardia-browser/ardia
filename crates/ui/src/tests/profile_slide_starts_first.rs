use std::sync::Arc;
use std::time::Duration;

use gpui::TestAppContext;
use parking_lot::Mutex;
use state::store::{Interest, Subscription};
use state::{Action, ProfileId};

use super::support::{Browser, SteppedClock, dot_selector};
use crate::UiHost;
use crate::msg::Msg;
use crate::sidebar::motion_clock;
use crate::sidebar::pager::{swiping, with_pager};

const STEP: Duration = Duration::from_millis(8);

type Switches = Arc<Mutex<Vec<(ProfileId, bool)>>>;

fn with_profiles(cx: &mut TestAppContext, names: &[&str]) -> (Browser, Vec<ProfileId>) {
    let browser = Browser::open(cx);
    for name in names {
        browser.create_profile(cx, name, None);
    }
    browser.redraw(cx);
    browser.settle_rows(cx);
    let order: Vec<ProfileId> = browser.state().profile_order.iter().cloned().collect();
    assert_eq!(order.len(), names.len() + 1);
    assert_eq!(browser.profile(), order[0]);
    (browser, order)
}

fn note_switches(browser: &Browser) -> (Subscription, Switches) {
    let window = browser.window.clone();
    let last = Mutex::new(browser.profile());
    let switches = Switches::default();
    let seen = switches.clone();
    let listening =
        browser
            .host
            .store()
            .subscribe(Interest::Window(window.clone()), move |update| {
                let Some(shown) = update.state.window(window.as_str()) else {
                    return;
                };
                let mut last = last.lock();
                if *last != shown.profile_id {
                    last.clone_from(&shown.profile_id);
                    let sliding = swiping(window.as_str(), motion_clock::now());
                    seen.lock().push((shown.profile_id.clone(), sliding));
                }
            });
    (listening, switches)
}

fn run(browser: &Browser, cx: &mut TestAppContext, command: &str) {
    browser.update(cx, |view, window, cx| view.run_command(command, window, cx));
    cx.run_until_parked();
}

fn position(browser: &Browser) -> f32 {
    with_pager(browser.window.as_str(), |pager| {
        pager.position(motion_clock::now())
    })
}

fn positions(browser: &Browser, cx: &mut TestAppContext) -> Vec<f32> {
    (0..60)
        .map(|_| {
            browser.redraw(cx);
            let drawn = position(browser);
            motion_clock::advance(STEP);
            drawn
        })
        .collect()
}

#[gpui::test]
fn a_shortcut_slides_like_a_click_and_starts_before_the_profile_changes(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let mut drawn = Vec::new();
    for by_click in [true, false] {
        let (browser, order) = with_profiles(cx, &["Work"]);
        let (_listening, switches) = note_switches(&browser);
        if by_click {
            browser.click(cx, dot_selector(&order[1]));
        } else {
            run(&browser, cx, "nextProfile");
        }
        assert_eq!(*switches.lock(), [(order[1].clone(), true)]);
        drawn.push(positions(&browser, cx));
    }
    assert_eq!(drawn[0], drawn[1]);
    assert!(drawn[1][0].abs() < 1e-4, "{:?}", drawn[1]);
    assert!(drawn[1][1] > 0.0 && drawn[1][1] < 1.0, "{:?}", drawn[1]);
    assert_eq!(drawn[1].last(), Some(&1.0));
}

#[gpui::test]
fn a_switch_from_the_profile_menu_starts_its_slide_first_too(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (browser, order) = with_profiles(cx, &["Work"]);
    let (_listening, switches) = note_switches(&browser);
    let switch = Msg::Store(Action::SwitchProfile {
        window: browser.window.clone(),
        profile: order[1].clone(),
    });
    browser.update(cx, |view, window, cx| view.handle(switch, window, cx));
    cx.run_until_parked();
    assert_eq!(*switches.lock(), [(order[1].clone(), true)]);
    assert_eq!(positions(&browser, cx).last(), Some(&1.0));
}

#[gpui::test]
fn quick_shortcuts_turn_the_slide_around_where_it_is(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    for (second, lands_on) in [("nextProfile", 2), ("previousProfile", 0)] {
        for drawn_between in [true, false] {
            let (browser, order) = with_profiles(cx, &["Work", "Travel"]);
            let (_listening, switches) = note_switches(&browser);
            run(&browser, cx, "nextProfile");
            if drawn_between {
                motion_clock::advance(STEP * 5);
                browser.redraw(cx);
            }
            let turned_at = position(&browser);
            run(&browser, cx, second);
            assert!((position(&browser) - turned_at).abs() < 1e-4);
            assert_eq!(switches.lock()[0], (order[1].clone(), true));
            assert_eq!(switches.lock()[1].0, order[lands_on]);
            assert_eq!(positions(&browser, cx).last(), Some(&(lands_on as f32)));
            assert_eq!(browser.profile(), order[lands_on]);
        }
    }
}

#[gpui::test]
fn a_refused_switch_leaves_the_sidebar_where_it_was(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (browser, order) = with_profiles(cx, &["Work"]);
    let pager = || with_pager(browser.window.as_str(), |pager| pager.clone());
    let before = pager();
    browser.host.set_decline_profile_switches(true);
    run(&browser, cx, "nextProfile");
    assert_eq!(pager(), before);
    assert_eq!(browser.profile(), order[0]);
    browser.host.set_decline_profile_switches(false);
    run(&browser, cx, "nextProfile");
    assert_eq!(positions(&browser, cx).last(), Some(&1.0));
}

#[gpui::test]
fn a_page_that_waits_for_the_slide_shows_no_card_in_its_place(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://waits.example");
    for waits in [false, true, false] {
        browser
            .host
            .set_pages_after_slide(waits.then(|| tab.clone()));
        browser.redraw(cx);
        assert_eq!(browser.bounds(cx, "web-placeholder").is_some(), !waits);
        assert_eq!(browser.bounds(cx, "web-after-slide").is_some(), waits);
    }
}

#[gpui::test]
fn a_shortcut_still_jumps_when_motion_is_reduced(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (browser, order) = with_profiles(cx, &["Work"]);
    cx.update(|cx| cx.set_reduce_motion(true));
    let (_listening, switches) = note_switches(&browser);
    run(&browser, cx, "nextProfile");
    assert_eq!(*switches.lock(), [(order[1].clone(), false)]);
    assert!(positions(&browser, cx).iter().all(|at| *at == 1.0));
    cx.update(|cx| cx.set_reduce_motion(false));
}
