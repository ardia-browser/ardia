use gpui::{TestAppContext, VisualTestContext};

use super::support::{Browser, setting, settle};
use crate::omnibox::Variant;

fn close(browser: &Browser, cx: &mut TestAppContext) {
    for _ in 0..3 {
        if !browser.view(cx, |view| view.panel().is_open()) {
            return;
        }
        browser.keys(cx, "escape");
    }
}

#[gpui::test]
fn the_command_bar_from_the_toolbar_field_stays_clear_of_the_sidebar_on_either_side(
    cx: &mut TestAppContext,
) {
    for side in ["left", "right"] {
        for narrowest in [false, true] {
            for opened_by in ["click", "cmd-l"] {
                let browser = Browser::open(cx);
                browser.new_tab(cx, "https://example.com/");
                setting(&browser, cx, "tabLayout", "sidebar");
                setting(&browser, cx, "addressBar", "toolbar");
                setting(&browser, cx, "commandBarPlacement", "field");
                setting(&browser, cx, "sidebarSide", side);
                if narrowest {
                    VisualTestContext::from_window(browser.handle.into(), cx).simulate_resize(
                        gpui::size(
                            gpui::px(ardia_theme::layout::MIN_WINDOW_WIDTH),
                            gpui::px(600.0),
                        ),
                    );
                    browser.redraw(cx);
                }
                let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar is drawn");
                if opened_by == "click" {
                    browser.click(cx, "url-field");
                } else {
                    browser.keys(cx, opened_by);
                }
                settle(&browser, cx);
                let case = format!(
                    "sidebar on the {side}, narrowest window {narrowest}, opened by {opened_by}"
                );
                assert_eq!(
                    browser.view(cx, |view| view.panel().variant),
                    Variant::Panel,
                    "{case}: the bar opens from the field"
                );
                let panel = browser
                    .bounds(cx, "command-panel")
                    .expect("the command bar is drawn");
                let clear = if side == "right" {
                    panel.right() <= sidebar.left()
                } else {
                    panel.left() >= sidebar.right()
                };
                assert!(
                    clear,
                    "{case}: the bar {panel:?} stays clear of the sidebar {sidebar:?}"
                );
                close(&browser, cx);
            }
        }
    }
}
