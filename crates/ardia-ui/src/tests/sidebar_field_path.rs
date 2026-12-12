use gpui::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};

use super::support::{Browser, setting};

const LAYOUT_ROUNDING: f32 = 0.5;

fn open_sidebar_field(cx: &mut TestAppContext, buttons: &str, url: &str) -> Browser {
    let browser = Browser::open(cx);
    setting(&browser, cx, "addressBar", "sidebar");
    setting(&browser, cx, "addressBarButtons", buttons);
    browser.new_tab(cx, url);
    browser.redraw(cx);
    browser
}

fn hover_the_address(browser: &Browser, cx: &mut TestAppContext) {
    let at = found(browser, cx, "arc-address-text").center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn found(browser: &Browser, cx: &mut TestAppContext, selector: &'static str) -> Bounds<Pixels> {
    browser
        .bounds(cx, selector)
        .unwrap_or_else(|| panic!("{selector} is on screen"))
}

fn assert_path_follows_host(browser: &Browser, cx: &mut TestAppContext, case: &str) {
    let host = found(browser, cx, "arc-address-host");
    let path = found(browser, cx, "url-trail-shown");
    assert!(host.size.width > gpui::px(0.0), "{case}: the host is drawn");
    let gap = f32::from(path.left() - host.right());
    assert!(
        gap.abs() <= LAYOUT_ROUNDING,
        "{case}: the path starts {gap} pt from the end of the host"
    );
}

#[gpui::test]
fn the_path_shown_on_hover_starts_where_the_host_ends(cx: &mut TestAppContext) {
    for buttons in ["hover", "always"] {
        for url in [
            "https://artificialanalysis.ai/zh/leader",
            "https://x.com/home",
            "https://site.example/a/path/much/longer/than/the/sidebar/field/can/show",
        ] {
            let browser = open_sidebar_field(cx, buttons, url);
            assert!(
                browser.bounds(cx, "url-trail-shown").is_none(),
                "{buttons} {url}: the path waits for the pointer"
            );
            hover_the_address(&browser, cx);
            assert_path_follows_host(&browser, cx, &format!("{buttons} {url}"));
        }
    }
}

#[gpui::test]
fn the_full_url_starts_its_path_where_the_host_ends(cx: &mut TestAppContext) {
    let browser = open_sidebar_field(cx, "hover", "https://x.com/home");
    browser.act(
        cx,
        ardia_state::Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set("showFullUrl", true),
            from_sync: false,
        },
    );
    browser.redraw(cx);
    assert_path_follows_host(&browser, cx, "at rest");
    hover_the_address(&browser, cx);
    assert_path_follows_host(&browser, cx, "hovered");
}
