use ardia_state::Action;
use ardia_state::settings::SettingsPatch;
use gpui::{Bounds, Modifiers, Pixels, TestAppContext, px};

use super::support::{Browser, InWindow, MacGlass, SteppedClock, apply_settings as settings};
use crate::host::{PendingUpdate, UpdateCommand, UpdateNotice};
use crate::mock::HostCall;

const LAYOUTS: &[&str] = &["sidebar", "top"];
const SIDEBARS: &[&str] = &["docked", "floating", "hidden"];
const ADDRESS_BARS: &[&str] = &["toolbar", "sidebar"];

fn ready() -> Option<PendingUpdate> {
    Some(PendingUpdate::ready("0.2.51 Nightly 2"))
}

fn downloading() -> Option<PendingUpdate> {
    Some(PendingUpdate::downloading(
        "0.2.53",
        38_400_000,
        Some(91_200_000),
    ))
}

fn control(browser: &Browser, cx: &mut TestAppContext) -> Option<(&'static str, Bounds<Pixels>)> {
    ["update-row", "update-button"]
        .into_iter()
        .find_map(|selector| {
            browser
                .bounds(cx, selector)
                .map(|bounds| (selector, bounds))
        })
}

fn with_download(browser: &Browser, cx: &mut TestAppContext) {
    browser.upsert_download(
        cx,
        ardia_state::downloads::Download {
            id: ardia_state::DownloadId::new("d-1"),
            url: "https://example.com/file.zip".into(),
            filename: "file.zip".into(),
            path: "/tmp/file.zip".into(),
            state: ardia_state::downloads::DownloadState::Finished,
            failure_reason: None,
            paused: false,
            dangerous: None,
            received: 10.0,
            total: 10.0,
            speed: 0.0,
            mime_type: "application/zip".into(),
            profile: None,
            off_the_record: None,
            staging: None,
            start_time: None,
            file: None,
            extra: Default::default(),
        },
    );
}

fn tabs_hidden(browser: &Browser) -> bool {
    !browser.state().sidebar_shown(browser.window.as_str())
}

fn window_size(browser: &Browser, cx: &mut TestAppContext) -> gpui::Size<Pixels> {
    browser.update(cx, |_, window, _| window.viewport_size())
}

fn inside(button: Bounds<Pixels>, size: gpui::Size<Pixels>) -> bool {
    button.origin.x >= px(0.0)
        && button.origin.y >= px(0.0)
        && button.origin.x + button.size.width <= size.width
        && button.origin.y + button.size.height <= size.height
}

fn overlaps(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let shared = a.intersect(&b);
    shared.size.width > px(0.5) && shared.size.height > px(0.5)
}

fn overlaps_scaled(a: Bounds<gpui::ScaledPixels>, b: Bounds<gpui::ScaledPixels>) -> bool {
    let shared = a.intersect(&b);
    shared.size.width > gpui::ScaledPixels::from(0.5)
        && shared.size.height > gpui::ScaledPixels::from(0.5)
}

fn edge_hover(browser: &Browser, cx: &mut TestAppContext, over: bool) {
    browser.update(cx, |view, window, cx| {
        view.handle(crate::msg::Msg::EdgeHover(over), window, cx)
    });
    cx.run_until_parked();
}

fn reveal(browser: &Browser, cx: &mut TestAppContext) {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(gpui::point(px(400.0), px(300.0)), None, Modifiers::none());
    visual.simulate_mouse_move(gpui::point(px(400.0), px(1.0)), None, Modifiers::none());
    visual.run_until_parked();
    for over in [true, false, true] {
        edge_hover(browser, cx, over);
    }
    browser.redraw(cx);
}

fn settled(browser: &Browser, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
    let frame = std::time::Duration::from_millis(16);
    let mut last = None;
    for _ in 0..90 {
        crate::sidebar::motion_clock::advance(frame);
        cx.executor().advance_clock(frame);
        browser.redraw(cx);
        let now = control(browser, cx).map(|(_, bounds)| bounds);
        if now.is_some() && now == last {
            return now;
        }
        last = now;
    }
    last
}

fn conceal(browser: &Browser, cx: &mut TestAppContext) {
    edge_hover(browser, cx, false);
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(gpui::point(px(400.0), px(300.0)), None, Modifiers::none());
    visual.run_until_parked();
}

fn chrome_hidden(browser: &Browser, cx: &mut TestAppContext) -> bool {
    tabs_hidden(browser) && browser.bounds(cx, "toolbar").is_none()
}

fn check(browser: &Browser, cx: &mut TestAppContext, label: &str) {
    browser.update(cx, |view, _, _| view.snap_dock(view.dock.target()));
    browser.redraw(cx);
    crate::sidebar::motion_clock::advance(crate::primitives::tokens::duration::LONG);
    browser.redraw(cx);
    browser.settle_rows(cx);
    let button = match control(browser, cx) {
        Some((selector, button)) => {
            let beside_tabs = browser.bounds(cx, "sidebar").is_some();
            assert_eq!(
                (selector, browser.bounds(cx, "update-button").is_some()),
                if beside_tabs {
                    ("update-row", false)
                } else {
                    ("update-button", true)
                },
                "{label}: the wrong update control is drawn"
            );
            button
        }
        None => {
            assert!(
                chrome_hidden(browser, cx),
                "{label}: the Update button is missing although tabs or a toolbar are shown"
            );
            reveal(browser, cx);
            browser.land_downloads(cx);
            let shown = settled(browser, cx);
            conceal(browser, cx);
            shown.unwrap_or_else(|| {
                panic!("{label}: with every bar hidden, revealing the tabs shows the Update button")
            })
        }
    };
    let size = window_size(browser, cx);
    assert!(
        inside(button, size),
        "{label}: {button:?} leaves the window {size:?}"
    );
    assert!(
        [
            crate::sidebar::update_button::HEIGHT,
            crate::sidebar::update_button::ICON_BOX,
            ardia_theme::layout::sidebar::row_height(),
        ]
        .iter()
        .any(|height| (f32::from(button.size.height) - height).abs() < 0.5),
        "{label}: {button:?} isn't a full-height pill, icon or row"
    );
    assert!(
        button.size.width >= button.size.height - px(0.5),
        "{label}: {button:?} is too narrow for its label"
    );
    if let Some(downloads) = browser.bounds(cx, "downloads-button") {
        assert!(
            !overlaps(button, downloads),
            "{label}: the Update button {button:?} covers downloads {downloads:?}"
        );
    }
}

#[gpui::test]
fn right_clicking_update_in_the_footer_keeps_the_new_tab_menu(cx: &mut TestAppContext) {
    let _linux = super::support::DrawnPlatform::on(cx, ardia_state::platform::Platform::Linux);
    let browser = Browser::open(cx);
    settings(
        &browser,
        cx,
        SettingsPatch::new().set("addressBar", "sidebar"),
    );
    browser.host.set_pending_update(ready());
    browser.redraw(cx);
    browser
        .host
        .set_update_notice(Some(UpdateNotice::Ready { closed: true }));
    browser.redraw(cx);
    let at = browser.drawn(cx, "update-button").center();
    assert!(browser.bounds(cx, "sidebar-footer").unwrap().contains(&at));
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(at, gpui::MouseButton::Right, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(visual.take_window_menu(), None);
    let menu = browser.view(cx, |view| view.ui.menu.clone());
    assert_eq!(menu, Some((crate::msg::MenuTarget::NewTab, at)));
}

#[gpui::test]
fn right_clicking_update_does_not_open_the_window_menu(cx: &mut TestAppContext) {
    let _linux = super::support::DrawnPlatform::on(cx, ardia_state::platform::Platform::Linux);
    let browser = Browser::open(cx);
    browser.host.set_pending_update(ready());
    browser.redraw(cx);
    let at = browser.drawn(cx, "update-row").center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_down(at, gpui::MouseButton::Right, Modifiers::none());
    visual.run_until_parked();
    assert_eq!(visual.take_window_menu(), None);
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn install_intent_prepares_only_a_ready_update_on_focus_or_sustained_hover(
    cx: &mut TestAppContext,
) {
    use super::support::{activate, other_window};
    use crate::primitives::controls::NATIVE_TOOLTIP_DELAY;

    let browser = Browser::open(cx);
    let other = other_window(cx);
    let prepared = || {
        let calls = browser.host.take_calls();
        assert!(!calls.contains(&HostCall::Update(UpdateCommand::Install)));
        calls.contains(&HostCall::Update(UpdateCommand::PrepareInstall))
    };
    for (pending, ready) in [(downloading(), false), (ready(), true)] {
        activate(cx, other);
        browser.host.set_pending_update(pending);
        browser.redraw(cx);
        browser.host.take_calls();
        activate(cx, browser.handle.into());
        assert_eq!(prepared(), ready);
        let at = browser.drawn(cx, "update-row").center();
        let mut visual = browser.visual(cx);
        visual.simulate_mouse_move(at, None, Modifiers::none());
        visual.run_until_parked();
        assert!(!prepared());
        visual.executor().advance_clock(NATIVE_TOOLTIP_DELAY);
        visual.run_until_parked();
        assert_eq!(prepared(), ready);
        visual.simulate_mouse_move(gpui::point(px(400.0), px(300.0)), None, Modifiers::none());
        visual.run_until_parked();
    }
}

#[gpui::test]
fn the_update_button_shows_only_while_an_update_waits(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "update-row").is_none());
    browser.host.set_pending_update(ready());
    browser.redraw(cx);
    assert!(browser.bounds(cx, "update-row").is_some());
    browser.click(cx, "update-row");
    assert!(
        browser
            .host
            .calls()
            .contains(&HostCall::Update(UpdateCommand::Install))
    );
    browser.host.set_pending_update(None);
    browser.redraw(cx);
    assert!(browser.bounds(cx, "update-row").is_none());
}

#[gpui::test]
fn clicking_the_update_button_installs_in_every_stage_with_constant_width(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let stages = [
        PendingUpdate::available("0.2.53"),
        PendingUpdate::downloading("0.2.53", 0, None),
        PendingUpdate::downloading("0.2.53", 38_400_000, Some(91_200_000)),
        PendingUpdate::extracting("0.2.53", Some(0.65)),
        PendingUpdate::ready("0.2.53"),
    ];
    let mut expected_width: Option<f32> = None;
    for stage in stages {
        browser.host.set_pending_update(Some(stage.clone()));
        browser.redraw(cx);
        let button = browser.drawn(cx, "update-row");
        assert_eq!(
            browser.bounds(cx, "update-row-fill").is_some(),
            stage.progress().is_some_and(|done| done > 0.0),
            "{stage:?}"
        );
        if let Some(width) = expected_width {
            assert!(
                (f32::from(button.size.width) - width).abs() < 0.5,
                "width jumped at {stage:?}: {button:?} vs {width}"
            );
        } else {
            expected_width = Some(f32::from(button.size.width));
        }
        browser.host.take_calls();
        browser.click(cx, "update-row");
        let calls = browser.host.calls();
        assert!(
            calls.contains(&HostCall::Update(UpdateCommand::Install)),
            "{stage:?}: {calls:?}"
        );
        assert!(
            !calls.iter().any(|call| matches!(
                call,
                HostCall::Utility(crate::host::UtilityWindowKind::Settings)
            )),
            "{stage:?}: {calls:?}"
        );
    }
}

#[gpui::test]
fn the_update_button_uses_liquid_glass_when_enabled_and_solid_when_classic(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.visual(cx).composite_mac_glass(true);
    crate::look::note_liquid_glass_available(true);
    for appearance in ["dark", "light"] {
        for (stage, glass) in [(downloading(), 1), (ready(), 0)] {
            browser.host.set_pending_update(stage.clone());
            settings(
                &browser,
                cx,
                SettingsPatch::new()
                    .set("appearance", appearance)
                    .set("interfaceStyle", "glass"),
            );
            browser.redraw(cx);
            crate::sidebar::motion_clock::advance(crate::sidebar::update_button::APPEAR);
            browser.redraw(cx);
            let button = browser.drawn(cx, "update-row");
            let glass_regions = cx.in_window(browser.handle.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                let scaled = button.scale(window.scale_factor());
                window
                    .rendered_scene()
                    .liquid_glass_regions
                    .iter()
                    .filter(|region| overlaps_scaled(region.bounds, scaled))
                    .count()
            });
            assert_eq!(
                glass_regions, glass,
                "expected {glass} liquid glass regions for update button ({appearance}, {stage:?})"
            );

            settings(
                &browser,
                cx,
                SettingsPatch::new()
                    .set("appearance", appearance)
                    .set("interfaceStyle", "classic"),
            );
            browser.redraw(cx);
            let button = browser.drawn(cx, "update-row");
            let classic_regions = cx.in_window(browser.handle.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                let scaled = button.scale(window.scale_factor());
                window
                    .rendered_scene()
                    .liquid_glass_regions
                    .iter()
                    .filter(|region| overlaps_scaled(region.bounds, scaled))
                    .count()
            });
            assert_eq!(
                classic_regions, 0,
                "expected 0 liquid glass regions in classic mode ({appearance}, {stage:?})"
            );
        }
    }
}

#[gpui::test]
fn the_update_button_runs_field_load_fill_and_sweeps_cleanly_into_ready(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    settings(
        &browser,
        cx,
        SettingsPatch::new()
            .set("interfaceStyle", "classic")
            .set("tabLayout", "top"),
    );
    let quads_in = |browser: &Browser, cx: &mut TestAppContext, button: Bounds<Pixels>| {
        browser.redraw(cx);
        cx.in_window(browser.handle.into(), |_, window, _| {
            let scaled = button.scale(window.scale_factor());
            window
                .painted_quads()
                .iter()
                .filter(|quad| overlaps_scaled(quad.bounds, scaled))
                .count()
        })
    };

    browser
        .host
        .set_pending_update(Some(PendingUpdate::available("0.2.53")));
    browser.redraw(cx);
    crate::sidebar::motion_clock::advance(crate::sidebar::update_button::APPEAR);
    browser.redraw(cx);
    let button = browser.drawn(cx, "update-button");
    let at_rest = quads_in(&browser, cx, button);
    assert!(at_rest > 0, "expected settled button quads");

    browser.host.set_pending_update(downloading());
    let _ = quads_in(&browser, cx, button);
    crate::sidebar::motion_clock::advance(crate::content::load_fill::LASTING_AFTER);
    let _ = quads_in(&browser, cx, button);
    crate::sidebar::motion_clock::advance(crate::content::load_fill::SHOW);
    let during_download = quads_in(&browser, cx, button);
    assert!(
        during_download > at_rest,
        "expected FieldLoadFill layers during download ({during_download} <= {at_rest})"
    );

    browser
        .host
        .set_pending_update(Some(PendingUpdate::ready("0.2.53")));
    let _ = quads_in(&browser, cx, button);
    crate::sidebar::motion_clock::advance(std::time::Duration::from_millis(120));
    let during_sweep = quads_in(&browser, cx, button);

    crate::sidebar::motion_clock::advance(
        crate::content::load_fill::FINISH
            + crate::content::load_fill::HOLD
            + crate::content::load_fill::HIDE,
    );
    let after_finish = quads_in(&browser, cx, button);
    assert!(
        during_sweep > after_finish,
        "expected FieldLoadFill finish sweep when transitioning to Ready ({during_sweep} <= {after_finish})"
    );
    crate::sidebar::motion_clock::advance(crate::primitives::tokens::duration::LONG);
    assert_eq!(
        quads_in(&browser, cx, button),
        after_finish,
        "expected FieldLoadFill to stay gone after the Ready sweep"
    );
}

#[gpui::test]
fn the_update_button_fits_every_layout(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.host.set_pending_update(ready());
    for downloads in [false, true] {
        if downloads {
            with_download(&browser, cx);
        }
        for layout in LAYOUTS {
            for sidebar in SIDEBARS {
                for minimal in [false, true] {
                    for address in ADDRESS_BARS {
                        for theme in ["light", "dark"] {
                            settings(
                                &browser,
                                cx,
                                SettingsPatch::new()
                                    .set("tabLayout", *layout)
                                    .set("autoHideTabs", *sidebar == "floating")
                                    .set("minimalismMode", minimal)
                                    .set("addressBar", *address)
                                    .set("appearance", theme),
                            );
                            browser.redraw(cx);
                            if (*sidebar == "hidden") != tabs_hidden(&browser) {
                                browser.keys(cx, "cmd-s");
                            }
                            check(
                                &browser,
                                cx,
                                &format!(
                                    "layout={layout} sidebar={sidebar} minimalism={minimal} address={address} theme={theme} downloads={downloads}"
                                ),
                            );
                        }
                    }
                }
            }
        }
    }
}

fn check_strip_controls(browser: &Browser, cx: &mut TestAppContext, shown: [bool; 3], case: &str) {
    let strip = browser.drawn(cx, "tab-strip");
    let controls = ["profile-indicator", "downloads-button", "update-button"];
    for (selector, expected) in controls.into_iter().zip(shown) {
        let button = browser.bounds(cx, selector);
        assert_eq!(button.is_some(), expected, "{case} {selector}");
        if let Some(button) = button {
            let top = button.top() - strip.top();
            let bottom = strip.bottom() - button.bottom();
            assert!(
                f32::from(top - bottom).abs() <= 1.,
                "{case} {selector} has gaps {top:?} and {bottom:?}"
            );
        }
    }
}

#[gpui::test]
fn trailing_controls_stay_centered_in_the_top_strip(cx: &mut TestAppContext) {
    use ardia_state::platform::Platform;

    for platform in [Platform::Mac, Platform::Windows, Platform::Linux] {
        let _platform = super::support::DrawnPlatform::on(cx, platform);
        for profile in [false, true] {
            let browser = Browser::open(cx);
            if profile {
                browser.create_profile(cx, "Work", None);
            }
            for downloads in [false, true] {
                if downloads {
                    with_download(&browser, cx);
                }
                for update in [false, true] {
                    browser
                        .host
                        .set_pending_update(if update { ready() } else { None });
                    for (frame, compact) in [0, 8, 12]
                        .into_iter()
                        .flat_map(|frame| [(frame, false), (frame, true)])
                    {
                        settings(
                            &browser,
                            cx,
                            SettingsPatch::new()
                                .set("tabLayout", "top")
                                .set("autoHideTabs", false)
                                .set("compactToolbar", compact)
                                .set("pageFrame", frame),
                        );
                        browser.redraw(cx);
                        let case = format!("{platform:?} frame={frame} compact={compact}");
                        check_strip_controls(&browser, cx, [profile, downloads, update], &case);
                    }
                }
            }
            browser.remove_window(cx);
        }
    }
}

#[gpui::test]
fn the_update_button_stays_in_a_narrow_window(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.host.set_pending_update(ready());
    with_download(&browser, cx);
    for layout in LAYOUTS {
        settings(&browser, cx, SettingsPatch::new().set("tabLayout", *layout));
        for width in [520.0, 760.0] {
            browser
                .visual(cx)
                .simulate_resize(gpui::size(px(width), px(560.0)));
            check(&browser, cx, &format!("layout={layout} width={width}"));
        }
    }
}

#[gpui::test]
fn the_update_button_shares_a_narrow_sidebar_with_downloads(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.host.set_pending_update(ready());
    with_download(&browser, cx);
    for n in 2..=13 {
        browser.act(
            cx,
            Action::CreateProfile {
                name: format!("Profile {n}"),
                color: None,
                icon: None,
            },
        );
    }
    for update in [
        downloading(),
        Some(PendingUpdate::downloading("0.2.53", 0, None)),
        Some(PendingUpdate::extracting("0.2.53", Some(0.65))),
        ready(),
    ] {
        browser.host.set_pending_update(update.clone());
        for address in ADDRESS_BARS {
            for width in [160.0, 190.0, 240.0] {
                settings(
                    &browser,
                    cx,
                    SettingsPatch::new()
                        .set("sidebarWidth", width)
                        .set("addressBar", *address),
                );
                let label = format!("sidebar width={width} address={address} update={update:?}");
                check(&browser, cx, &label);
                let button = control(&browser, cx).expect("the update control").1;
                let sidebar = browser.drawn(cx, "sidebar");
                assert!(
                    button.origin.x >= sidebar.origin.x
                        && button.origin.x + button.size.width
                            <= sidebar.origin.x + sidebar.size.width,
                    "{label}: {button:?} leaves the sidebar {sidebar:?}"
                );
                for id in browser.state().profile_order.iter() {
                    let dot =
                        browser.drawn(cx, Box::leak(format!("profile-dot:{id}").into_boxed_str()));
                    assert!(
                        !overlaps(dot, button)
                            && dot.origin.x + dot.size.width
                                <= sidebar.origin.x + sidebar.size.width + px(0.5),
                        "{label}: the dot {dot:?} runs under {button:?} or out of {sidebar:?}"
                    );
                }
            }
        }
    }
}

#[gpui::test]
fn closing_the_row_never_installs_and_leaves_a_corner_button_clear_of_the_dots(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    with_download(&browser, cx);
    for n in 2..=9 {
        browser.create_profile(cx, &format!("Profile {n}"), None);
    }
    settings(
        &browser,
        cx,
        SettingsPatch::new()
            .set("addressBar", "sidebar")
            .set("sidebarWidth", 190.0),
    );
    browser.host.set_pending_update(ready());
    browser.redraw(cx);
    browser.host.take_calls();
    browser.click(cx, "update-row-close");
    let calls = browser.host.take_calls();
    assert!(calls.contains(&HostCall::Update(UpdateCommand::CloseNotice)));
    assert!(!calls.contains(&HostCall::Update(UpdateCommand::Install)));

    browser
        .host
        .set_update_notice(Some(UpdateNotice::Ready { closed: true }));
    browser.redraw(cx);
    assert!(browser.bounds(cx, "update-row").is_none());
    let button = browser.drawn(cx, "update-button");
    let downloads = browser.drawn(cx, "downloads-button");
    let sidebar = browser.drawn(cx, "sidebar");
    assert_eq!(button.size, downloads.size);
    assert!(
        (downloads.left() - sidebar.left() - (sidebar.right() - button.right())).abs() < px(1.0)
    );
    for id in browser.state().profile_order.iter() {
        let dot = browser.drawn(cx, Box::leak(format!("profile-dot:{id}").into_boxed_str()));
        assert!(
            !overlaps(dot, button) && !overlaps(dot, downloads),
            "{dot:?}"
        );
    }
    browser.click(cx, "update-button");
    assert!(
        browser
            .host
            .calls()
            .contains(&HostCall::Update(UpdateCommand::Install))
    );
}

#[gpui::test]
fn a_failed_update_tries_again_and_a_restart_cannot_be_pressed_twice(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    for (notice, command) in [
        (UpdateNotice::CheckFailed, Some(UpdateCommand::Check)),
        (UpdateNotice::DownloadFailed, Some(UpdateCommand::Check)),
        (UpdateNotice::UpToDate, Some(UpdateCommand::CloseNotice)),
        (UpdateNotice::Checking, None),
        (UpdateNotice::Restarting, None),
    ] {
        browser.host.set_update_notice(Some(notice));
        browser.redraw(cx);
        browser.host.take_calls();
        browser.click(cx, "update-row");
        let sent: Vec<_> = browser
            .host
            .take_calls()
            .into_iter()
            .filter(|call| matches!(call, HostCall::Update(_)))
            .collect();
        assert_eq!(
            sent,
            command
                .map(HostCall::Update)
                .into_iter()
                .collect::<Vec<_>>(),
            "{notice:?}"
        );
        assert_eq!(
            browser.bounds(cx, "update-row-close").is_some(),
            notice.closable(),
            "{notice:?}"
        );
    }
}

#[gpui::test]
fn the_update_row_follows_the_sidebar_text_size(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.host.set_pending_update(ready());
    let mut title_height = |size: &str| {
        settings(
            &browser,
            cx,
            SettingsPatch::new().set("sidebarTextSize", size),
        );
        browser.redraw(cx);
        browser.drawn(cx, "update-row-title").size.height
    };
    let normal = title_height("default");
    let larger = title_height("larger");
    assert!(larger > normal, "{larger:?} <= {normal:?}");
}

#[gpui::test]
fn closing_a_ready_update_flies_its_icon_from_the_row_to_the_corner(cx: &mut TestAppContext) {
    use crate::sidebar::{motion_clock, update_close};

    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    settings(
        &browser,
        cx,
        SettingsPatch::new().set("addressBar", "sidebar"),
    );
    let close = |cx: &mut TestAppContext| {
        browser.host.set_pending_update(ready());
        browser.host.set_update_notice(None);
        browser.redraw(cx);
        let row = browser.drawn(cx, "update-row");
        let mark = browser.drawn(cx, "update-row-mark");
        browser.click(cx, "update-row-close");
        browser
            .host
            .set_update_notice(Some(UpdateNotice::Ready { closed: true }));
        browser.redraw(cx);
        (row, mark)
    };
    let apart =
        |a: gpui::Point<Pixels>, b: gpui::Point<Pixels>| ((a.x - b.x).abs(), (a.y - b.y).abs());
    let near = |a, b| {
        let (x, y) = apart(a, b);
        x < px(1.0) && y < px(1.0)
    };

    for full_footer in [false, true] {
        if full_footer {
            with_download(&browser, cx);
            browser.create_profile(cx, "Work", None);
        }
        let (row, row_mark) = close(cx);
        let start = browser.drawn(cx, "update-button-mark");
        assert!(
            near(start.center(), row_mark.center()),
            "{full_footer}: {start:?} {row_mark:?}"
        );
        assert_eq!(browser.drawn(cx, "update-row-fading"), row, "{full_footer}");

        let home = browser.drawn(cx, "update-button").center();
        let mut left = apart(start.center(), home);
        for _ in 0..10 {
            motion_clock::advance(update_close::FLIGHT / 10);
            browser.redraw(cx);
            let now = apart(browser.drawn(cx, "update-button-mark").center(), home);
            assert!(now.0 <= left.0 && now.1 <= left.1, "{left:?} {now:?}");
            left = now;
        }
        assert!(left.0 < px(1.0) && left.1 < px(1.0), "{left:?}");

        motion_clock::advance(crate::primitives::tokens::duration::LONG);
        browser.redraw(cx);
        assert!(browser.bounds(cx, "update-button-mark").is_none());
        assert!(browser.bounds(cx, "update-row-fading").is_none());
        assert!(browser.bounds(cx, "update-button").is_some());
    }

    cx.update(|cx| cx.set_reduce_motion(true));
    close(cx);
    let still = browser.drawn(cx, "update-button-mark").center();
    let home = browser.drawn(cx, "update-button").center();
    assert!(near(still, home), "{still:?} {home:?}");
}

#[gpui::test]
fn a_closed_update_keeps_its_corner_button_however_many_profiles_there_are(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    with_download(&browser, cx);
    browser.host.set_pending_update(ready());
    browser
        .host
        .set_update_notice(Some(UpdateNotice::Ready { closed: true }));
    for n in 2..=13 {
        browser.act(
            cx,
            Action::CreateProfile {
                name: format!("Profile {n}"),
                color: None,
                icon: (n < 9).then(|| "🏠".into()),
            },
        );
        for width in [160.0, 190.0, 256.0] {
            settings(
                &browser,
                cx,
                SettingsPatch::new()
                    .set("addressBar", "sidebar")
                    .set("sidebarWidth", width),
            );
            browser.redraw(cx);
            let label = format!("{n} profiles, sidebar width {width}");
            let button = browser
                .bounds(cx, "update-button")
                .unwrap_or_else(|| panic!("{label}: no way to restart"));
            let downloads = browser.drawn(cx, "downloads-button");
            for id in browser.state().profile_order.iter() {
                let dot =
                    browser.drawn(cx, Box::leak(format!("profile-dot:{id}").into_boxed_str()));
                assert!(
                    !overlaps(dot, button) && !overlaps(dot, downloads),
                    "{label}: {dot:?} touches {button:?} or {downloads:?}"
                );
            }
        }
    }
}
