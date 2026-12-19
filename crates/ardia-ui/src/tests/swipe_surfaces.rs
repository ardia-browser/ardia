use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, ProfileId, TabId};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};

use super::support::{Browser, tab_row_selector};

struct Rig {
    browser: Browser,
    home: ProfileId,
    middle: TabId,
}

fn settings(browser: &Browser, cx: &mut TestAppContext, patch: SettingsPatch) {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch,
            from_sync: false,
        },
    );
    browser.redraw(cx);
}

fn rig(cx: &mut TestAppContext, patch: SettingsPatch) -> Rig {
    let browser = Browser::open(cx);
    settings(&browser, cx, patch);
    let tile = browser.new_tab(cx, "https://tile.test/");
    browser.act(
        cx,
        Action::PinTabs {
            tabs: vec![tile],
            pin: Some(ardia_state::model::TabPin::TILE),
        },
    );
    browser.new_tab(cx, "https://first.test/");
    let middle = browser.new_tab(cx, "https://middle.test/");
    browser.new_tab(cx, "https://last.test/");
    browser.act(
        cx,
        Action::ActivateTab {
            tab: middle.clone(),
        },
    );
    let home = profile(&browser);
    browser.act(
        cx,
        Action::CreateProfile {
            name: "Work".into(),
            color: Some(ardia_theme::ProfileColor::Green),
            icon: None,
        },
    );
    browser.act(
        cx,
        Action::SwitchProfile {
            window: browser.window.clone(),
            profile: home.clone(),
        },
    );
    browser.act(
        cx,
        Action::ActivateTab {
            tab: middle.clone(),
        },
    );
    browser.redraw(cx);
    browser.settle_rows(cx);
    Rig {
        browser,
        home,
        middle,
    }
}

fn profile(browser: &Browser) -> ProfileId {
    browser
        .state()
        .window(browser.window.as_str())
        .expect("window")
        .profile_id
        .clone()
}

fn swipe(browser: &Browser, cx: &mut TestAppContext, at: gpui::Point<gpui::Pixels>, dx: f32) {
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    let event = |delta: f32, phase: gpui::ScrollPhase| gpui::ScrollEvent {
        position: at,
        delta: gpui::ScrollDelta::Pixels(point(px(delta), px(0.0))),
        gesture_phase: phase,
        touch_phase: match phase {
            gpui::ScrollPhase::Began => gpui::TouchPhase::Started,
            gpui::ScrollPhase::Ended => gpui::TouchPhase::Ended,
            _ => gpui::TouchPhase::Moved,
        },
        ..gpui::ScrollEvent::default()
    };
    visual.simulate_event(event(0.0, gpui::ScrollPhase::Began));
    for _ in 0..12 {
        visual.simulate_event(event(dx, gpui::ScrollPhase::Changed));
    }
    visual.simulate_event(event(0.0, gpui::ScrollPhase::Ended));
    visual.run_until_parked();
    browser.redraw(cx);
    browser.settle_rows(cx);
}

fn point_on(
    rig: &Rig,
    cx: &mut TestAppContext,
    surface: &str,
) -> Option<gpui::Point<gpui::Pixels>> {
    let b = &rig.browser;
    Some(match surface {
        "field" => b.bounds(cx, "arc-address")?.center(),
        "favourites" => b.bounds(cx, "pinned-grid")?.center(),
        "title" => b
            .bounds(cx, "profile-title")
            .or_else(|| b.bounds(cx, "sidebar-header"))?
            .center(),
        "tab list" => b.bounds(cx, tab_row_selector(&rig.middle))?.center(),
        "empty area" => {
            let list = b.bounds(cx, tab_row_selector(&rig.middle))?;
            let footer = b.bounds(cx, "sidebar-footer")?;
            point(list.center().x, footer.top() - px(40.0))
        }
        "footer" => b.bounds(cx, "sidebar-footer")?.center(),
        "toolbar" => b.bounds(cx, "toolbar")?.center(),
        "page" => b.bounds(cx, "page")?.center(),
        _ => return None,
    })
}

fn outcome(cx: &mut TestAppContext, bar: &str, tabs: Option<bool>, surface: &str) -> (bool, bool) {
    let mut patch = SettingsPatch::new().set("addressBar", bar);
    if let Some(on) = tabs {
        patch = patch.set("swipeBetweenTabs", on);
    }
    let rig = rig(cx, patch);
    let at = point_on(&rig, cx, surface).unwrap_or_else(|| panic!("{bar}: {surface} is on screen"));
    swipe(&rig.browser, cx, at, -30.0);
    let space = profile(&rig.browser) != rig.home;
    if space {
        rig.browser.act(
            cx,
            Action::SwitchProfile {
                window: rig.browser.window.clone(),
                profile: rig.home.clone(),
            },
        );
    }
    (space, rig.browser.active() != rig.middle)
}

const SIDEBAR_SURFACES: [&str; 6] = [
    "field",
    "favourites",
    "title",
    "tab list",
    "empty area",
    "footer",
];

#[gpui::test]
fn every_sidebar_surface_swipes_between_spaces_and_the_toolbar_stays_still_by_default(
    cx: &mut TestAppContext,
) {
    for surface in SIDEBAR_SURFACES {
        assert_eq!(
            outcome(cx, "sidebar", None, surface),
            (true, false),
            "{surface}"
        );
    }
    for surface in ["favourites", "tab list", "footer"] {
        assert_eq!(
            outcome(cx, "toolbar", None, surface),
            (true, false),
            "toolbar bar: {surface}"
        );
    }
    assert_eq!(outcome(cx, "toolbar", None, "toolbar"), (false, false));
}

#[gpui::test]
fn a_theme_that_asks_for_it_makes_the_toolbar_swipe_between_spaces(cx: &mut TestAppContext) {
    use ardia_theme::theme_look::{
        LayoutOptions, ThemeLook, ThreadLook, ToolbarSwipe, set_thread_look,
    };
    set_thread_look(ThreadLook::Override(Box::new(ThemeLook {
        layout: LayoutOptions {
            toolbar_swipe: ToolbarSwipe::Spaces,
            ..Default::default()
        },
        ..Default::default()
    })));
    assert_eq!(outcome(cx, "toolbar", None, "toolbar"), (true, false));
    assert_eq!(outcome(cx, "toolbar", Some(true), "toolbar"), (false, true));
    set_thread_look(ThreadLook::Clear);
}

#[gpui::test]
fn swiping_between_tabs_when_chosen_keeps_the_field_and_toolbar_on_tabs(cx: &mut TestAppContext) {
    assert_eq!(outcome(cx, "sidebar", Some(true), "field"), (false, true));
    assert_eq!(outcome(cx, "toolbar", Some(true), "toolbar"), (false, true));
    for surface in ["favourites", "tab list", "empty area", "footer"] {
        assert_eq!(
            outcome(cx, "sidebar", Some(true), surface),
            (true, false),
            "{surface}"
        );
    }
}

#[gpui::test]
fn a_swipe_over_the_page_switches_neither_space_nor_tab(cx: &mut TestAppContext) {
    for tabs in [None, Some(true)] {
        assert_eq!(
            outcome(cx, "sidebar", tabs, "page"),
            (false, false),
            "{tabs:?}"
        );
    }
}
