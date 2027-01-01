use gpui::{AnyWindowHandle, Bounds, Pixels, TestAppContext, VisualTestContext, px, size};

use super::support::{Browser, OpenWindow, click_selector, leak, open_settings};
use crate::report::state::ReportView;
use crate::settings::TITLEBAR;
use crate::settings::panes::PANE_BOTTOM;
use crate::settings::rows::Pane;

const SHORT: f32 = 420.0;

fn resize(cx: &mut TestAppContext, window: AnyWindowHandle, width: f32, height: f32) {
    cx.simulate_window_resize(window, size(px(width), px(height)));
    cx.run_until_parked();
}

fn shown(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    selector: &'static str,
) -> Option<Bounds<Pixels>> {
    let mut visual = VisualTestContext::from_window(window, cx);
    visual.run_until_parked();
    visual.debug_bounds(selector)
}

fn hidden_stops(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    view: &'static str,
    key: &str,
    presses: usize,
) -> Vec<(usize, Bounds<Pixels>)> {
    let mut hidden = Vec::new();
    for press in 0..presses {
        cx.simulate_keystrokes(window, key);
        let view = shown(cx, window, view).expect("the scrolling view is drawn");
        if let Some(ring) = shown(cx, window, "focus-ring")
            && (ring.top() < view.top() || ring.bottom() > view.bottom())
        {
            hidden.push((press, ring));
        }
    }
    hidden
}

#[gpui::test]
fn tab_keeps_every_settings_control_between_the_title_bar_and_the_bottom_fade(
    cx: &mut TestAppContext,
) {
    let (_, handle) = open_settings(cx);
    let window: AnyWindowHandle = handle.into();
    resize(cx, window, 900.0, SHORT);
    let mut scrolled = 0;
    for pane in Pane::ALL {
        let selector = leak(format!("settings-pane:{}", pane.title()));
        click_selector(cx, window, selector);
        let offset =
            |cx: &mut TestAppContext| handle.read_view(cx, |view, _| view.scroll.offset().y);
        let start = offset(cx);
        for key in ["tab", "shift-tab"] {
            for press in 0..40 {
                cx.simulate_keystrokes(window, key);
                let view = shown(cx, window, "settings-content").expect("the page is drawn");
                let Some(ring) = shown(cx, window, "focus-ring") else {
                    continue;
                };
                let on_page = ring.left() >= view.left() && ring.top() >= view.top() + px(TITLEBAR);
                let in_nav_or_bar = ring.left() < view.left()
                    || ring.bottom() <= view.top() + px(TITLEBAR) && offset(cx) == px(0.);
                assert!(
                    in_nav_or_bar || on_page && ring.bottom() <= view.bottom() - px(PANE_BOTTOM),
                    "{pane:?}: {key} {press} left {ring:?} outside {view:?}"
                );
            }
            scrolled += usize::from(offset(cx) != start);
        }
    }
    assert!(scrolled > 0, "no page was long enough to scroll");
}

#[gpui::test]
fn tab_keeps_every_control_of_a_tall_sheet_on_screen(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let window: AnyWindowHandle = browser.handle.into();
    resize(cx, window, 900.0, SHORT);
    browser.host.set_report(Some(ReportView {
        window: Some(browser.window.clone()),
        ..ReportView::default()
    }));
    browser.redraw(cx);
    assert!(shown(cx, window, "report-sheet").is_some());
    for key in ["tab", "shift-tab"] {
        assert_eq!(
            hidden_stops(cx, window, "report-sheet", key, 24),
            Vec::new(),
            "{key} left the keyboard on a control outside the sheet"
        );
    }
}
