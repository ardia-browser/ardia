use ardia_state::model::Orientation;
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, TabId};
use gpui::{Corners, Hsla, TestAppContext};

use super::support::{Browser, SteppedClock, handle_of, settle};
use crate::host::UiHost;

fn frameless(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open(cx);
    browser
        .host
        .set_window_corner(Some(crate::WindowCorner::same(26.0)));
    browser.patch(cx, SettingsPatch::new().set("pageFrame", 0));
    browser
}

fn mount(browser: &Browser, cx: &mut TestAppContext, tabs: &[&TabId]) {
    for (n, tab) in tabs.iter().enumerate() {
        browser
            .host
            .set_native_views((*tab).clone(), Some(handle_of(0x1000 * (n + 1))), None);
    }
    browser.redraw(cx);
}

fn page(browser: &Browser, cx: &mut TestAppContext, tab: &TabId) -> [f32; 4] {
    let corners: Corners<gpui::Pixels> = browser
        .update(cx, |view, _, cx| view.natives.corners(tab, cx))
        .expect("the page is mounted");
    [
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    ]
    .map(f32::from)
}

fn card(browser: &Browser, cx: &mut TestAppContext) -> [f32; 4] {
    painted(browser, cx, "content-card", |fill| fill.l > 0.)
}

fn painted(
    browser: &Browser,
    cx: &mut TestAppContext,
    selector: &'static str,
    filled: impl Fn(Hsla) -> bool,
) -> [f32; 4] {
    let bounds = browser.drawn(cx, selector);
    let (quads, scale) = browser.update(cx, |_, window, _| {
        (window.painted_quads(), window.scale_factor())
    });
    let near = |a: gpui::ScaledPixels, b: gpui::Pixels| (a.0 / scale - f32::from(b)).abs() < 0.5;
    let pieces: Vec<[f32; 4]> = quads
        .iter()
        .filter(|quad| {
            quad.background.as_solid().is_some_and(&filled)
                && near(quad.bounds.origin.x, bounds.origin.x)
                && near(quad.bounds.size.width, bounds.size.width)
                && near(quad.bounds.size.height, bounds.size.height)
        })
        .map(|quad| {
            let r = quad.corner_radii;
            [r.top_left, r.top_right, r.bottom_right, r.bottom_left].map(|radius| radius.0 / scale)
        })
        .collect();
    assert!(!pieces.is_empty(), "{selector} paints its fill");
    std::array::from_fn(|corner| pieces.iter().map(|piece| piece[corner]).fold(0., f32::max))
}

#[gpui::test]
fn the_page_curves_beside_the_docked_sidebar_and_stays_square_once_it_hides(
    cx: &mut TestAppContext,
) {
    let browser = frameless(cx);
    let tab = browser.active();
    for (side, under_toolbar, whole_card) in [
        ("left", [0., 0., 0., 26.], [26., 0., 0., 26.]),
        ("right", [0., 0., 26., 0.], [0., 26., 26., 0.]),
    ] {
        let set = |cx: &mut TestAppContext, address: &str, rounded: bool| {
            browser.patch(
                cx,
                SettingsPatch::new()
                    .set("sidebarSide", side)
                    .set("addressBar", address)
                    .set("roundedCorners", rounded),
            );
            mount(&browser, cx, &[&tab]);
            (page(&browser, cx, &tab), card(&browser, cx))
        };
        assert_eq!(set(cx, "toolbar", false), ([0.; 4], [0.; 4]), "{side}: off");
        assert_eq!(
            set(cx, "toolbar", true),
            (under_toolbar, whole_card),
            "{side}: on"
        );
        assert_eq!(
            set(cx, "sidebar", true),
            (whole_card, whole_card),
            "{side}: with the address bar in the sidebar the page is the whole card"
        );
        browser.toggle_sidebar(cx);
        settle(&browser, cx);
        assert_eq!(
            (page(&browser, cx, &tab), card(&browser, cx)),
            ([0.; 4], [0.; 4]),
            "{side}: hidden"
        );
        browser.toggle_sidebar(cx);
        settle(&browser, cx);
    }
}

#[gpui::test]
fn the_dimming_behind_a_peek_curves_with_the_page(cx: &mut TestAppContext) {
    let browser = frameless(cx);
    browser
        .host
        .store()
        .dispatch(Action::OpenPeek {
            window: browser.window.clone(),
            url: "https://peek.example/article".into(),
            source: Some(browser.active()),
        })
        .expect("a peek");
    cx.run_until_parked();
    browser.open_peek_fully(cx);
    for (rounded, expected) in [(false, [0.; 4]), (true, [26., 0., 0., 26.])] {
        browser.patch(cx, SettingsPatch::new().set("roundedCorners", rounded));
        browser.redraw(cx);
        let dimming = painted(&browser, cx, "peek-scrim", |fill| {
            fill.l == 0. && fill.a > 0.
        });
        assert_eq!(dimming, expected, "rounded: {rounded}");
    }
}

#[gpui::test]
fn only_the_split_pane_against_the_sidebar_curves(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = frameless(cx);
    browser.patch(cx, SettingsPatch::new().set("roundedCorners", true));
    for orientation in [Orientation::Horizontal, Orientation::Vertical] {
        let first = browser.new_tab(cx, "https://first.example");
        let second = browser.new_tab(cx, "https://second.example");
        browser.split_tabs(cx, vec![first.clone(), second.clone()], orientation);
        browser.settle_split_motion(cx);
        mount(&browser, cx, &[&first, &second]);
        let curved = [0., 0., 0., 26.];
        let expected = match orientation {
            Orientation::Horizontal => (curved, [0.; 4]),
            Orientation::Vertical => ([0.; 4], curved),
        };
        assert_eq!(
            (page(&browser, cx, &first), page(&browser, cx, &second)),
            expected,
            "{orientation:?}"
        );
    }
}
