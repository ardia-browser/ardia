use gpui::{TestAppContext, point, px, size};

use super::support::{Browser, a11y_focus};
use crate::mock::HostCall;
use crate::report::sheet::sheet_max_height;
use crate::report::state::{ReportCommand, ReportView};

fn open_sheet(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    browser.host.set_report(Some(ReportView {
        window: Some(browser.window.clone()),
        ..ReportView::default()
    }));
    browser.redraw(cx);
    browser
}

fn commands(browser: &Browser) -> Vec<ReportCommand> {
    browser
        .host
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::Report(command) => Some(command),
            _ => None,
        })
        .collect()
}

fn last_description(browser: &Browser) -> Option<String> {
    commands(browser).into_iter().rev().find_map(|c| match c {
        ReportCommand::SetDescription(text) => Some(text),
        _ => None,
    })
}

fn sends(browser: &Browser) -> usize {
    commands(browser)
        .iter()
        .filter(|c| **c == ReportCommand::Send)
        .count()
}

#[gpui::test]
fn return_in_the_description_starts_a_new_line_instead_of_sending(cx: &mut TestAppContext) {
    let browser = open_sheet(cx);
    browser.keys(cx, "tab");
    browser.typed(cx, "Tabs vanish");
    browser.keys(cx, "enter");
    browser.typed(cx, "after a restart");
    browser.keys(cx, "shift-enter");
    browser.typed(cx, "every time");
    assert_eq!(
        last_description(&browser).as_deref(),
        Some("Tabs vanish\nafter a restart\nevery time")
    );
    assert_eq!(
        sends(&browser),
        0,
        "Return never sends from the description"
    );
    browser.keys(cx, "cmd-enter");
    assert_eq!(sends(&browser), 1, "Cmd-Return sends from the description");
}

#[gpui::test]
fn return_in_the_title_still_sends(cx: &mut TestAppContext) {
    let browser = open_sheet(cx);
    browser.typed(cx, "Tabs vanish");
    browser.keys(cx, "enter");
    assert_eq!(sends(&browser), 1);
    assert!(
        commands(&browser).contains(&ReportCommand::SetTitle("Tabs vanish".into())),
        "the title stays one line"
    );
}

fn focus_backwards_to(browser: &Browser, cx: &mut TestAppContext, label: &str) {
    for _ in 0..30 {
        browser.keys(cx, "shift-tab");
        if a11y_focus(browser, cx).1 == label {
            return;
        }
    }
    panic!("Shift-Tab never reaches {label}");
}

fn assert_ring_is_inside_the_scroll_viewport(
    browser: &Browser,
    cx: &mut TestAppContext,
    label: &str,
) {
    let viewport = browser.drawn(cx, "report-sheet-scroll");
    let ring = browser.drawn(cx, "focus-ring");
    assert_eq!(
        ring.intersect(&viewport),
        ring,
        "the scroll viewport clips the {label} focus ring"
    );
}

#[gpui::test]
fn the_scroll_viewport_never_clips_the_first_or_last_focus_ring(cx: &mut TestAppContext) {
    let browser = open_sheet(cx);
    browser
        .visual(cx)
        .simulate_resize(size(px(1280.0), px(800.0)));
    for label in ["Bug", "Send"] {
        focus_backwards_to(&browser, cx, label);
        assert_ring_is_inside_the_scroll_viewport(&browser, cx, label);
    }
}

#[gpui::test]
fn a_short_window_caps_the_sheet_and_scrolls_to_the_whole_send_ring(cx: &mut TestAppContext) {
    let browser = open_sheet(cx);
    let mut visual = browser.visual(cx);
    visual.simulate_resize(size(px(1280.0), px(400.0)));
    focus_backwards_to(&browser, cx, "Send");
    let sheet = browser.drawn(cx, "report-sheet");
    assert_eq!(sheet.size.height, crate::scale::px(sheet_max_height(400.0)));
    visual.simulate_event(gpui::ScrollEvent {
        position: sheet.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.0), px(-2000.0))),
        ..Default::default()
    });
    browser.redraw(cx);
    assert_ring_is_inside_the_scroll_viewport(&browser, cx, "Send");
}
