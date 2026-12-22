use std::time::Duration;

use ardia_state::settings::SettingsPatch;
use ardia_state::shortcuts::Platform;
use ardia_state::windows::WindowKind;
use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext, px};

use super::support::{Browser, DrawnPlatform, apply_settings_and_redraw, bounds};
use crate::UiHost;
use crate::sidebar::motion_clock;
use crate::window::caption_buttons::trailing_corner::Corner;
use crate::window::layout::{ChromeLayout, LayoutInput, chrome_layout};
use ardia_state::model::EffectiveLayout;
use ardia_theme::dusk::{CAPTION_BUTTON as BUTTON, TITLE_BAND};

const ROW: [&str; 4] = [
    "app-menu",
    "caption-minimize",
    "caption-maximize",
    "caption-close",
];

fn window_width(browser: &Browser, cx: &mut TestAppContext) -> Pixels {
    browser.update(cx, |_, window, _| window.viewport_size().width)
}

fn row(browser: &Browser, cx: &mut TestAppContext, case: &str) -> Vec<Bounds<Pixels>> {
    ROW.iter()
        .map(|selector| {
            browser
                .bounds(cx, selector)
                .unwrap_or_else(|| panic!("{case}: {selector} is drawn"))
        })
        .collect()
}

fn assert_flush(row: &[Bounds<Pixels>], right: Pixels, case: &str) {
    for pair in row.windows(2) {
        assert_eq!(pair[0].right(), pair[1].left(), "{case}: no gaps");
        assert_eq!(pair[0].size, pair[1].size, "{case}: one size");
    }
    assert_eq!(row[0].top(), px(0.0), "{case}: touches the top edge");
    assert_eq!(row[3].right(), right, "{case}: touches the right edge");
}

fn overlaps(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    a.left() < b.right() && b.left() < a.right() && a.top() < b.bottom() && b.top() < a.bottom()
}

const LAYOUTS: [(&str, &str, &str); 6] = [
    ("sidebar", "right", "sidebar"),
    ("sidebar", "right", "toolbar"),
    ("sidebar", "left", "sidebar"),
    ("sidebar", "left", "toolbar"),
    ("top", "right", "sidebar"),
    ("top", "left", "toolbar"),
];

#[gpui::test]
fn dusk_keeps_the_window_buttons_in_the_top_right_corner_of_every_layout(cx: &mut TestAppContext) {
    ardia_theme::dusk::with_enabled(|| {
        let _windows = DrawnPlatform::on(cx, Platform::Windows);
        let browser = Browser::open(cx);
        let right = window_width(&browser, cx);
        for (tabs, side, address) in LAYOUTS {
            for compact in [false, true] {
                for minimal in [false, true] {
                    let case = format!(
                        "{tabs} tabs, {side}, address in {address}, compact {compact}, minimal {minimal}"
                    );
                    apply_settings_and_redraw(
                        &browser,
                        cx,
                        SettingsPatch::new()
                            .set("tabLayout", tabs)
                            .set("sidebarSide", side)
                            .set("addressBar", address)
                            .set("sidebarWidth", 356)
                            .set("compactToolbar", compact)
                            .set("minimalismMode", minimal),
                    );
                    let row = row(&browser, cx, &case);
                    assert_flush(&row, right, &case);
                    assert_eq!(row[3].size.width, px(BUTTON), "{case}: full size");
                    assert!(row[3].size.height >= px(32.0), "{case}: {:?}", row[3]);
                    let layout = browser.view(cx, |view| view.layout.expect("a layout"));
                    let page = layout.page();
                    let beside = page.right() <= f32::from(row[0].left()) + 0.5;
                    let below = page.y >= f32::from(row[0].bottom()) - 2.5;
                    assert!(beside || below, "{case}: page {page:?} clears {:?}", row[0]);
                    if layout.sidebar.is_some() && side == "right" {
                        assert!(
                            f32::from(row[3].bottom()) <= layout.header,
                            "{case}: {:?} stays above the pinned tabs",
                            row[3]
                        );
                    }
                    for control in [
                        "arc-sidebar-toggle",
                        "arc-back",
                        "arc-reload",
                        "toolbar-reload",
                        "toolbar-action:url-bookmark",
                        "tab-strip-controls",
                        "profile-indicator",
                    ] {
                        if let Some(bounds) = browser.bounds(cx, control) {
                            assert!(
                                row.iter().all(|button| !overlaps(*button, bounds)),
                                "{case}: {control} {bounds:?} stays clear of {:?}",
                                row[0]
                            );
                        }
                    }
                }
            }
        }
    });
}

const INCOGNITO_CUES: [&str; 6] = [
    "profile-indicator",
    "profile-indicator-icon",
    "arc-address-incognito",
    "url-incognito",
    "auto-hide-incognito",
    "arc-hidden-incognito",
];

#[gpui::test]
fn dusk_shows_one_incognito_cue_clear_of_every_button_at_every_width(cx: &mut TestAppContext) {
    ardia_theme::dusk::with_enabled(|| {
        let _windows = DrawnPlatform::on(cx, Platform::Windows);
        let browser = Browser::open_kind(cx, WindowKind::Incognito, |_| {});
        browser.new_tab(cx, "https://one.example/");
        let mut wrong = Vec::new();
        for hidden in [None, Some("addressField")] {
            let hide: Vec<&str> = hidden.into_iter().collect();
            let _look = super::theme_layout::wear(serde_json::json!({"layout": {"hide": hide}}));
            for (tabs, side, address) in LAYOUTS {
                for width in [160, 165, 170, 175, 190, 240, 356] {
                    for minimal in [false, true] {
                        let case = format!(
                            "{tabs} tabs, {side}, address in {address}, {width} px, minimal {minimal}, theme hides {hide:?}"
                        );
                        apply_settings_and_redraw(
                            &browser,
                            cx,
                            SettingsPatch::new()
                                .set("tabLayout", tabs)
                                .set("sidebarSide", side)
                                .set("addressBar", address)
                                .set("sidebarWidth", width)
                                .set("minimalismMode", minimal),
                        );
                        let cues: Vec<_> = INCOGNITO_CUES
                            .iter()
                            .filter_map(|cue| Some((*cue, browser.bounds(cx, cue)?)))
                            .collect();
                        let [(cue, drawn)] = cues[..] else {
                            wrong.push(format!("{case}: cues {cues:?}"));
                            continue;
                        };
                        for control in ROW.into_iter().chain([
                            "arc-sidebar-toggle",
                            "arc-back",
                            "arc-forward",
                            "arc-reload",
                        ]) {
                            if let Some(button) = browser.bounds(cx, control)
                                && overlaps(drawn, button)
                            {
                                wrong.push(format!(
                                    "{case}: {cue} {drawn:?} covers {control} {button:?}"
                                ));
                            }
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    });
}

#[gpui::test]
fn dusk_keeps_the_window_buttons_when_the_tabs_hide(cx: &mut TestAppContext) {
    ardia_theme::dusk::with_enabled(|| {
        let _windows = DrawnPlatform::on(cx, Platform::Windows);
        for side in ["left", "right"] {
            let browser = Browser::open(cx);
            apply_settings_and_redraw(
                &browser,
                cx,
                SettingsPatch::new()
                    .set("sidebarSide", side)
                    .set("addressBar", "sidebar")
                    .set("sidebarWidth", 356),
            );
            motion_clock::step_by_hand();
            browser.toggle_sidebar(cx);
            browser.redraw(cx);
            motion_clock::advance(Duration::from_secs(2));
            cx.executor().advance_clock(Duration::from_secs(2));
            browser.redraw(cx);
            browser.redraw(cx);
            motion_clock::run_freely();
            let right = window_width(&browser, cx);
            assert_flush(&row(&browser, cx, side), right, side);
            let layout = browser.view(cx, |view| view.layout.expect("a layout"));
            assert_eq!(layout.sidebar, None, "{side}: hidden");
            assert_eq!(layout.card.y, TITLE_BAND, "{side}: the page starts below");
            assert!(
                browser.bounds(cx, "caption-corner-plate").is_none(),
                "{side}: nothing covers the page"
            );
        }
    });
}

fn docked(layout: EffectiveLayout, trailing: bool, full_screen: bool) -> ChromeLayout {
    chrome_layout(LayoutInput {
        dock: 1.0,
        trailing,
        full_screen,
        ..LayoutInput::for_tests(layout)
    })
}

#[gpui::test]
fn dusk_docks_at_the_top_never_move_the_window_buttons_off_their_row(cx: &mut TestAppContext) {
    ardia_theme::dusk::with_enabled(|| {
        let _windows = DrawnPlatform::on(cx, Platform::Windows);
        for (layout, trailing) in [
            (EffectiveLayout::ArcSidebar, false),
            (EffectiveLayout::ArcSidebar, true),
            (EffectiveLayout::Sidebar, true),
            (EffectiveLayout::TopStrip, false),
        ] {
            let resting = docked(layout, trailing, false);
            let mut railed = resting;
            railed.reserve_docks_and_side_panels([0.0, 300.0, 220.0, 0.0], 0.0);
            assert_eq!(
                Corner::of(&railed),
                Corner::of(&resting),
                "{layout:?}, trailing {trailing}"
            );
        }
        let mut toolbar = docked(EffectiveLayout::Sidebar, false, false);
        toolbar.reserve_docks_and_side_panels([0.0, 0.0, 220.0, 0.0], 0.0);
        let corner = Corner::of(&toolbar).expect("a corner");
        assert_eq!(corner.top, toolbar.card.y, "they follow their toolbar");
        assert!(corner.in_toolbar);
        assert!(corner.metrics.height <= toolbar.toolbar_row);
    });
}

#[gpui::test]
fn dusk_buttons_stay_on_the_toolbar_row_above_a_bookmarks_bar(cx: &mut TestAppContext) {
    ardia_theme::dusk::with_enabled(|| {
        let _windows = DrawnPlatform::on(cx, Platform::Windows);
        let mut layout = docked(EffectiveLayout::Sidebar, false, false);
        layout.toolbar = layout.toolbar_row + 40.0;
        let corner = Corner::of(&layout).expect("a corner");
        assert!(corner.in_toolbar && !corner.on_page);
        assert!(corner.metrics.height <= layout.card.y + layout.toolbar_row);
        layout.toolbar_row = 20.0;
        let collapsed = Corner::of(&layout).expect("a corner");
        assert!(collapsed.on_page, "a collapsed row puts them on a plate");
    });
}

#[gpui::test]
fn dusk_menu_still_opens_once_the_toolbar_scrolls_away(cx: &mut TestAppContext) {
    ardia_theme::dusk::with_enabled(|| {
        let _windows = DrawnPlatform::on(cx, Platform::Windows);
        let browser = Browser::open(cx);
        motion_clock::step_by_hand();
        apply_settings_and_redraw(
            &browser,
            cx,
            SettingsPatch::new()
                .set("sidebarSide", "left")
                .set("addressBar", "toolbar")
                .set("hideToolbarWhileScrolling", true),
        );
        browser.host.scroll_toolbar_down(&browser.active());
        browser.redraw(cx);
        motion_clock::advance(Duration::from_secs(2));
        browser.redraw(cx);
        assert!(browser.bounds(cx, "toolbar").is_none(), "scrolled away");
        assert!(browser.bounds(cx, "caption-corner-plate").is_some());
        let menu = browser.drawn(cx, "app-menu").center();
        let close = browser.drawn(cx, "caption-close").center();
        let mut visual = browser.visual(cx);
        visual.simulate_mouse_move(menu, None, gpui::Modifiers::none());
        assert_eq!(visual.window_control_under_mouse(), None);
        visual.simulate_mouse_move(close, None, gpui::Modifiers::none());
        assert_eq!(
            visual.window_control_under_mouse(),
            Some(gpui::WindowControlArea::Close)
        );
        motion_clock::run_freely();
    });
}

#[test]
fn dusk_hides_the_tab_indicator_only_where_tabs_cannot_join_a_container() {
    use crate::popovers::tab_menu_extras::TAB_CONTAINERS;
    use crate::settings::rows::{ROWS, System};
    let shown = || {
        ROWS.iter()
            .find(|row| row.id == "profiles.containerIndicator")
            .expect("the row exists")
            .available_in(&System::default())
    };
    assert!(shown());
    ardia_theme::dusk::with_enabled(|| assert_eq!(shown(), TAB_CONTAINERS));
}

#[gpui::test]
fn dusk_leaves_full_screen_without_window_buttons(cx: &mut TestAppContext) {
    ardia_theme::dusk::with_enabled(|| {
        let _windows = DrawnPlatform::on(cx, Platform::Windows);
        let layout = docked(EffectiveLayout::ArcSidebar, false, true);
        assert_eq!(layout.caption_corner, None);
        assert_eq!(layout.card.y, layout.frame.inset);
    });
}

#[gpui::test]
fn dusk_settings_puts_its_window_buttons_on_the_right(cx: &mut TestAppContext) {
    ardia_theme::dusk::with_enabled(|| {
        let _windows = DrawnPlatform::on(cx, Platform::Windows);
        cx.update(crate::bind_global_keybindings);
        let shared: std::sync::Arc<dyn UiHost> = crate::mock::MockUiHost::fresh();
        let handle = super::support::settings_window(cx, shared);
        cx.run_until_parked();
        let mut v = VisualTestContext::from_window(handle.into(), cx);
        let right = v.update(|window, _| window.viewport_size().width);
        let close = bounds(&mut v, "caption-close");
        let minimize = bounds(&mut v, "caption-minimize");
        let search = bounds(&mut v, "settings-search");
        let title = bounds(&mut v, "settings-title");
        assert_eq!(close.right(), right);
        assert_eq!(close.top(), px(0.0));
        assert!(title.right() <= minimize.left(), "{title:?} {minimize:?}");
        assert!(search.top() < close.bottom(), "search moves into the row");
    });
}
