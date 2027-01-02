use gpui::{TestAppContext, VisualTestContext};
use state::platform::Platform;

use super::support::{Browser, SteppedClock, setting, settle};
use crate::host_data::SidePanelView;
use crate::omnibox::Variant;
use crate::sidebar::strip_layout::TRAFFIC_LIGHTS_WIDTH;

#[gpui::test]
fn the_command_bar_from_the_toolbar_field_stays_clear_of_the_sidebar_on_either_side(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    for side in ["left", "right"] {
        for narrowest in [false, true] {
            for opened_by in ["click", "cmd-l"] {
                let browser = Browser::open_on(cx, Platform::Mac);
                browser.new_tab(cx, "https://example.com/");
                setting(&browser, cx, "tabLayout", "sidebar");
                setting(&browser, cx, "addressBar", "toolbar");
                setting(&browser, cx, "commandBarPlacement", "field");
                setting(&browser, cx, "sidebarSide", side);
                if narrowest {
                    VisualTestContext::from_window(browser.handle.into(), cx).simulate_resize(
                        gpui::size(gpui::px(theme::layout::MIN_WINDOW_WIDTH), gpui::px(600.0)),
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
                browser.remove_window(cx);
            }
        }
    }
}

#[gpui::test]
fn an_extension_side_panel_never_pushes_the_command_bar_onto_the_window_buttons(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    for side in ["left", "right"] {
        for width in [700.0, 900.0, 1280.0] {
            let browser = Browser::open_on(cx, Platform::Mac);
            browser.new_tab(cx, "https://example.com/");
            setting(&browser, cx, "tabLayout", "sidebar");
            setting(&browser, cx, "addressBar", "toolbar");
            setting(&browser, cx, "commandBarPlacement", "field");
            setting(&browser, cx, "sidebarSide", side);
            VisualTestContext::from_window(browser.handle.into(), cx)
                .simulate_resize(gpui::size(gpui::px(width), gpui::px(600.0)));
            browser.host.set_side_panel(
                browser.window.clone(),
                Some(SidePanelView {
                    extension_id: "ext-side".into(),
                    title: "Bitwarden".into(),
                    icon: None,
                    view: None,
                    opened: 1,
                }),
            );
            settle(&browser, cx);
            let case = format!("sidebar on the {side}, window {width} wide");
            assert!(
                browser.view(cx, |view| view
                    .layout
                    .is_some_and(|layout| layout.card.w < layout.unreserved_card.w)),
                "{case}: the side panel takes room from the page"
            );
            let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar is drawn");
            browser.keys(cx, "cmd-l");
            settle(&browser, cx);
            assert_eq!(
                browser.view(cx, |view| view.panel().variant),
                Variant::Panel,
                "{case}: the bar opens from the field"
            );
            let panel = browser
                .bounds(cx, "command-panel")
                .expect("the command bar is drawn");
            let clear = if side == "right" {
                panel.right() <= sidebar.left() && panel.left() >= gpui::px(TRAFFIC_LIGHTS_WIDTH)
            } else {
                panel.left() >= sidebar.right()
            };
            assert!(
                clear,
                "{case}: the bar {panel:?} stays clear of the window buttons and the sidebar {sidebar:?}"
            );
            browser.remove_window(cx);
        }
    }
}
