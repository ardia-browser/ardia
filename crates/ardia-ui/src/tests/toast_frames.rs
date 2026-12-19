use std::time::Duration;

use ardia_state::Action;
use ardia_state::windows::{Toast, ToastKind};
use gpui::TestAppContext;

use super::support::{Browser, InWindow, SteppedClock};
use crate::UiHost;
use crate::popovers::toast::{TOAST_MS, checking, copied, toast};
use crate::popovers::toast_motion::{ARRIVE_DROP, ARRIVE_MS, LEAVE_MS, LEAVE_RISE};
use crate::sidebar::motion_clock;

const FRAME: Duration = Duration::from_millis(8);

fn push(browser: &Browser, cx: &mut TestAppContext, toast: Toast) -> u64 {
    let id = toast.id;
    browser.act(
        cx,
        Action::PushToast {
            window: browser.window.clone(),
            toast,
        },
    );
    browser.redraw(cx);
    id
}

fn step(browser: &Browser, cx: &mut TestAppContext) {
    motion_clock::advance(FRAME);
    cx.executor().advance_clock(FRAME);
    browser.redraw(cx);
}

pub(super) fn settle(browser: &Browser, cx: &mut TestAppContext, ms: f32) {
    for _ in 0..(ms / FRAME.as_millis() as f32).ceil() as usize {
        step(browser, cx);
    }
}

fn top(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) -> Option<f32> {
    browser
        .bounds(cx, selector)
        .map(|bounds| f32::from(bounds.origin.y))
}

fn shown_ids(browser: &Browser) -> Vec<u64> {
    browser
        .host
        .store()
        .snapshot()
        .window(browser.window.as_str())
        .map(|window| window.chrome.toasts.iter().map(|t| t.id).collect())
        .unwrap_or_default()
}

fn largest_step(values: &[f32]) -> f32 {
    values
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max)
}

#[gpui::test]
fn toast_announcements_reflect_the_current_message_and_urgency(cx: &mut TestAppContext) {
    use gpui::accesskit::{Live, Role};

    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.update(cx, |_, window, _| window.activate_a11y_for_tests());
    let now = motion_clock::now_ms();
    let mut id = None;
    for (mut next, role, live) in [
        (checking("Checking…", now), Role::Status, Live::Polite),
        (copied("Up to date", now), Role::Status, Live::Polite),
        (
            toast("Check failed", ToastKind::Error, None, now),
            Role::Alert,
            Live::Assertive,
        ),
    ] {
        next.id = *id.get_or_insert(next.id);
        let text = next.message.clone();
        push(&browser, cx, next);
        settle(&browser, cx, ARRIVE_MS);
        cx.in_window(browser.handle.into(), |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let tree = window.a11y_tree_for_tests().unwrap();
            let node = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == role && node.label() == Some(text.as_str()))
                .expect("toast message");
            assert_eq!(node.1.live(), Some(live));
        });
    }
}

#[gpui::test]
fn a_slow_update_check_animates_one_toast_in_place(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let id = push(
        &browser,
        cx,
        checking("Checking Nightly…", motion_clock::now_ms()),
    );
    settle(&browser, cx, ARRIVE_MS);
    let wait = Duration::from_millis(TOAST_MS as u64 * 2);
    motion_clock::advance(wait);
    cx.executor().advance_clock(wait);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "toast-spinner").is_some());
    let before = browser.drawn(cx, "toast");
    let mut current = copied("You're up to date on Nightly.", motion_clock::now_ms());
    current.id = id;
    push(&browser, cx, current);
    assert_eq!(shown_ids(&browser), vec![id]);
    assert!(browser.bounds(cx, "toast-leaving").is_none());
    assert!(browser.bounds(cx, "toast-changing-title").is_some());
    let mut widths = vec![f32::from(before.size.width)];
    for _ in 0..40 {
        let frame = browser.drawn(cx, "toast");
        assert_eq!(frame.top(), before.top());
        assert!((frame.center().x - before.center().x).abs() <= gpui::px(1.));
        widths.push(f32::from(frame.size.width));
        step(&browser, cx);
    }
    let growth = widths.last().unwrap() - widths[0];
    assert!(
        growth > 0. && largest_step(&widths) < growth / 2.,
        "{widths:?}"
    );
    assert!(browser.bounds(cx, "toast-changing-title").is_none());
    settle(&browser, cx, crate::popovers::toast_motion::COPIED_SETTLED);
    assert!(browser.bounds(cx, "toast-spinner").is_none());
    let life = Duration::from_millis(TOAST_MS as u64);
    motion_clock::advance(life);
    cx.executor().advance_clock(life);
    browser.redraw(cx);
    settle(&browser, cx, LEAVE_MS as f32 + FRAME.as_millis() as f32);
    assert!(shown_ids(&browser).is_empty());
}

#[gpui::test]
fn copying_again_keeps_the_shown_toast_in_place_instead_of_dropping_it_in_again(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    push(
        &browser,
        cx,
        copied("Copied Current URL", motion_clock::now_ms()),
    );
    settle(&browser, cx, ARRIVE_MS + 100.0);
    let resting = top(&browser, cx, "toast").expect("the toast is drawn");
    let again = push(
        &browser,
        cx,
        copied("Copied Current URL", motion_clock::now_ms()),
    );
    assert_eq!(
        shown_ids(&browser),
        vec![again],
        "the newest copy owns the toast"
    );
    let mut tops = vec![resting, top(&browser, cx, "toast").expect("still drawn")];
    for _ in 0..40 {
        step(&browser, cx);
        tops.extend(top(&browser, cx, "toast"));
    }
    assert!(
        tops.iter().all(|y| (y - resting).abs() < 0.5),
        "the refreshed toast stays put instead of blinking out and dropping {ARRIVE_DROP}pt in again: {tops:?}"
    );
    assert!(
        browser.bounds(cx, "toast-leaving").is_none(),
        "the copy it replaced does not linger"
    );
}

#[gpui::test]
fn a_repeated_toast_glides_from_its_slot_to_the_bottom_of_the_stack(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let now = motion_clock::now_ms();
    push(&browser, cx, copied("Copied Current URL", now));
    push(
        &browser,
        cx,
        toast("Saved to Downloads", ToastKind::Info, None, now),
    );
    settle(&browser, cx, ARRIVE_MS + 200.0);
    let upper = top(&browser, cx, "toast-slot:0").expect("upper slot");
    let lower = top(&browser, cx, "toast-slot:1").expect("lower slot");
    push(
        &browser,
        cx,
        copied("Copied Current URL", motion_clock::now_ms()),
    );
    let mut moved = vec![upper, top(&browser, cx, "toast-slot:1").expect("moved")];
    let mut lifted = vec![lower, top(&browser, cx, "toast-slot:0").expect("lifted")];
    for _ in 0..40 {
        step(&browser, cx);
        moved.extend(top(&browser, cx, "toast-slot:1"));
        lifted.extend(top(&browser, cx, "toast-slot:0"));
    }
    assert!(
        (moved[1] - upper).abs() < 0.5,
        "the copy toast starts where it was, not at the bottom: {moved:?}"
    );
    assert!(
        moved.windows(2).all(|pair| pair[1] >= pair[0] - 0.01),
        "{moved:?}"
    );
    assert!(
        (lifted[1] - lower).abs() < 0.5,
        "the other toast starts where it was: {lifted:?}"
    );
    assert!(
        lifted.windows(2).all(|pair| pair[1] <= pair[0] + 0.01),
        "{lifted:?}"
    );
    assert!(
        (moved.last().unwrap() - lower).abs() < 0.5 && (lifted.last().unwrap() - upper).abs() < 0.5,
        "they end swapped: {moved:?} {lifted:?}"
    );
}

#[gpui::test]
fn a_toast_pushed_out_of_a_full_stack_rises_out_instead_of_vanishing(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let now = motion_clock::now_ms();
    let first = push(&browser, cx, toast("One", ToastKind::Info, None, now));
    for message in ["Two", "Three"] {
        push(&browser, cx, toast(message, ToastKind::Info, None, now));
    }
    settle(&browser, cx, ARRIVE_MS + 200.0);
    let oldest = top(&browser, cx, "toast-slot:0").expect("the oldest toast");
    push(
        &browser,
        cx,
        toast("Four", ToastKind::Info, None, motion_clock::now_ms()),
    );
    assert!(!shown_ids(&browser).contains(&first));
    let mut rising = vec![
        top(&browser, cx, "toast-leaving")
            .expect("the pushed-out toast is still drawn as it leaves"),
    ];
    assert!(
        (rising[0] - oldest).abs() < 0.5,
        "it leaves from its own slot: {oldest} vs {rising:?}"
    );
    for _ in 0..(LEAVE_MS as usize / FRAME.as_millis() as usize + 2) {
        step(&browser, cx);
        rising.extend(top(&browser, cx, "toast-leaving"));
    }
    assert!(
        rising.windows(2).all(|pair| pair[1] <= pair[0] + 0.01),
        "{rising:?}"
    );
    assert!(largest_step(&rising) < ARRIVE_DROP * 0.6, "{rising:?}");
    assert!(
        rising[0] - rising.last().unwrap() > LEAVE_RISE * 0.5,
        "it rises as it fades: {rising:?}"
    );
    assert!(
        browser.bounds(cx, "toast-leaving").is_none(),
        "gone once the rise-out ends"
    );
}

#[gpui::test]
fn under_reduce_motion_a_pushed_out_toast_goes_at_once(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    let now = motion_clock::now_ms();
    for message in ["One", "Two", "Three", "Four"] {
        push(&browser, cx, toast(message, ToastKind::Info, None, now));
    }
    let lingering = browser.bounds(cx, "toast-leaving");
    cx.update(|cx| cx.set_reduce_motion(false));
    assert!(lingering.is_none());
}
