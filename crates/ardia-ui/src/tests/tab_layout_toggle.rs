use std::sync::Arc;

use ardia_state::commands::{COMMANDS, Command};
use ardia_state::model::TabLayout;
use ardia_state::shortcuts::{Platform, ShiftLayer, Shortcut, default_sources};
use ardia_state::windows::WindowKind;
use gpui::{SharedString, TestAppContext};

use super::support::settings_window;
use super::support::{Browser, DrawnPlatform, FRAME, OpenWindow, SteppedClock};
use crate::mock::MockUiHost;
use crate::msg::Msg;
use crate::popovers::context_menu::{MenuEntry, find};
use crate::sidebar::app_menu::app_menu;
use crate::sidebar::motion_clock;
use crate::{UiHost, bind_global_keybindings};
use ardia_state::model::TabPin;
use ardia_state::settings::SettingsPatch;

const TOGGLE: &str = "toggleTabLayout";

fn layout(browser: &Browser) -> TabLayout {
    browser.state().tab_layout(browser.window.as_str())
}

fn settle_morph(browser: &Browser, cx: &mut TestAppContext) {
    browser.redraw(cx);
    for _ in 0..40 {
        let running = browser.view(cx, |view| view.layout_morph.running(motion_clock::now()));
        if !running {
            return;
        }
        motion_clock::advance(FRAME);
        browser.redraw(cx);
    }
    panic!("layout morph did not settle");
}

#[gpui::test]
fn the_layout_shortcut_and_command_flip_between_the_sidebar_and_top_tabs(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    assert_eq!(layout(&browser), TabLayout::Sidebar);
    browser.keys(cx, "shift-cmd-s");
    assert_eq!(layout(&browser), TabLayout::Top);
    settle_morph(&browser, cx);
    assert!(browser.bounds(cx, "tab-strip").is_some());
    assert!(browser.bounds(cx, "sidebar").is_none());
    browser.keys(cx, "shift-cmd-s");
    assert_eq!(layout(&browser), TabLayout::Sidebar);
    settle_morph(&browser, cx);
    assert!(browser.bounds(cx, "sidebar").is_some());
    assert!(browser.bounds(cx, "tab-strip").is_none());
    browser.update(cx, |view, window, cx| {
        view.handle(Msg::command(TOGGLE), window, cx)
    });
    cx.run_until_parked();
    settle_morph(&browser, cx);
    assert_eq!(layout(&browser), TabLayout::Top);
    assert!(browser.bounds(cx, "tab-strip").is_some());
}

#[gpui::test]
fn clicking_the_chrome_toggle_morphs_and_cleanly_reverses_mid_flight(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let pinned = browser.active();
    browser.set_pin(cx, &pinned, Some(TabPin::Tile { folder: None }));
    browser.new_tab(cx, "https://example.com/second");
    browser.redraw(cx);
    let start_card = browser.view(cx, |view| view.chrome_layout().expect("layout").card);
    assert!(browser.bounds(cx, "tab-layout-toggle").is_some());

    browser.click(cx, "tab-layout-toggle");
    assert_eq!(layout(&browser), TabLayout::Top);
    assert!(browser.view(cx, |view| view.layout_morph.running(motion_clock::now())));

    for _ in 0..5 {
        motion_clock::advance(FRAME);
        browser.redraw(cx);
    }
    let mid = browser.view(cx, |view| view.chrome_layout().expect("mid layout"));
    assert!(mid.morph.active);
    assert!(mid.sidebar.is_some() && mid.strip.is_some());
    assert!(mid.card.x < start_card.x && mid.card.x > mid.frame.inset);
    assert!(mid.card.y > start_card.y);
    let mid_t = browser.view(cx, |view| view.layout_morph.value(motion_clock::now()));

    browser.keys(cx, "shift-cmd-s");
    assert_eq!(layout(&browser), TabLayout::Sidebar);
    let after_turn_t = browser.view(cx, |view| view.layout_morph.value(motion_clock::now()));
    assert!((after_turn_t - mid_t).abs() < 1e-4);
    settle_morph(&browser, cx);
    let returned = browser.view(cx, |view| view.chrome_layout().expect("returned"));
    assert!(!returned.morph.active);
    assert!((returned.card.x - start_card.x).abs() < 1.0);
    assert!((returned.card.y - start_card.y).abs() < 1.0);

    browser.click(cx, "tab-layout-toggle");
    settle_morph(&browser, cx);
    assert_eq!(layout(&browser), TabLayout::Top);
    assert!(browser.bounds(cx, "tab-strip").is_some());
    assert!(browser.bounds(cx, "sidebar").is_none());
    assert!(browser.bounds(cx, "tab-layout-toggle").is_some());

    browser.click(cx, "tab-layout-toggle");
    settle_morph(&browser, cx);
    assert_eq!(layout(&browser), TabLayout::Sidebar);
    assert!(browser.bounds(cx, "sidebar").is_some());
    assert!(browser.bounds(cx, "tab-strip").is_none());
}

#[gpui::test]
fn layout_morph_respects_reduce_motion_right_sidebar_minimalism_and_hidden_tabs(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    cx.update(|cx| cx.set_reduce_motion(true));
    browser.click(cx, "tab-layout-toggle");
    browser.redraw(cx);
    assert_eq!(layout(&browser), TabLayout::Top);
    assert!(!browser.view(cx, |view| view.layout_morph.running(motion_clock::now())));
    assert!(browser.bounds(cx, "tab-strip").is_some());
    assert!(browser.bounds(cx, "sidebar").is_none());
    cx.update(|cx| cx.set_reduce_motion(false));

    browser.create_profile(cx, "Work", None);
    browser.patch(
        cx,
        SettingsPatch::new()
            .set("sidebarWidth", 240.0)
            .set("sidebarSide", "right"),
    );
    browser.click(cx, "tab-layout-toggle");
    for _ in 0..4 {
        motion_clock::advance(FRAME);
        browser.redraw(cx);
    }
    let mid_right = browser.view(cx, |view| view.chrome_layout().expect("mid right"));
    assert!(mid_right.morph.active && mid_right.trailing);
    settle_morph(&browser, cx);
    assert_eq!(layout(&browser), TabLayout::Sidebar);
    assert!(browser.bounds(cx, "tab-layout-toggle").is_some());

    browser.patch(cx, SettingsPatch::new().set("minimalismMode", true));
    browser.redraw(cx);
    assert!(browser.bounds(cx, "tab-layout-toggle").is_none());
    browser.keys(cx, "shift-cmd-s");
    settle_morph(&browser, cx);
    assert_eq!(layout(&browser), TabLayout::Top);

    browser.patch(cx, SettingsPatch::new().set("minimalismMode", false));
    browser.toggle_sidebar(cx);
    browser.update(cx, |view, _, _| view.snap_dock(0.0));
    browser.redraw(cx);
    browser.keys(cx, "shift-cmd-s");
    browser.redraw(cx);
    assert!(!browser.view(cx, |view| view.layout_morph.running(motion_clock::now())));
}

#[gpui::test]
fn chrome_layout_toggle_clears_tabs_and_window_controls_across_platforms(cx: &mut TestAppContext) {
    let overlap = |a: gpui::Bounds<gpui::Pixels>, b: gpui::Bounds<gpui::Pixels>| {
        a.left() < b.right() && b.left() < a.right() && a.top() < b.bottom() && b.top() < a.bottom()
    };
    for platform in [Platform::Mac, Platform::Linux, Platform::Windows] {
        let _drawn = DrawnPlatform::on(cx, platform);
        let browser = Browser::open(cx);
        let tab = browser.active();
        browser.redraw(cx);
        let sidebar_toggle = browser.drawn(cx, "tab-layout-toggle");
        for control in [
            "app-menu",
            "caption-minimize",
            "caption-maximize",
            "caption-close",
        ] {
            if let Some(bounds) = browser.bounds(cx, control) {
                assert!(
                    !overlap(sidebar_toggle, bounds),
                    "{platform:?}: sidebar toggle {sidebar_toggle:?} overlaps {control} {bounds:?}"
                );
            }
        }
        browser.set_tab_layout(cx, TabLayout::Top);
        browser.redraw(cx);
        let toggle = browser.drawn(cx, "tab-layout-toggle");
        let chip = browser.drawn(cx, super::support::tab_selector("strip-tab", &tab));
        assert!(
            toggle.right() <= chip.left(),
            "{platform:?}: toggle {toggle:?} overlaps first tab {chip:?}"
        );
        for control in [
            "app-menu",
            "caption-minimize",
            "caption-maximize",
            "caption-close",
        ] {
            if let Some(bounds) = browser.bounds(cx, control) {
                assert!(
                    !overlap(toggle, bounds),
                    "{platform:?}: strip toggle {toggle:?} overlaps {control} {bounds:?}"
                );
            }
        }
    }
}

#[test]
fn every_platform_binds_the_layout_toggle_to_one_unshared_chord() {
    let expected = Shortcut::parse_glyphs("⇧⌘S").expect("keys");
    for platform in [Platform::Mac, Platform::Linux, Platform::Windows] {
        let sources = default_sources(platform, &[]);
        let map = crate::keybindings::resolve_bindings_on(
            &sources,
            std::iter::empty(),
            &ShiftLayer::us(),
        );
        let bound = *map
            .primary(TOGGLE)
            .unwrap_or_else(|| panic!("{platform:?} binds {TOGGLE}"));
        assert!(
            map.layer().same_press(bound, expected),
            "{platform:?} binds {TOGGLE} to {}",
            bound.format(platform)
        );
        let sharing: Vec<&str> = sources
            .iter()
            .map(|source| source.id.as_str())
            .filter(|id| *id != TOGGLE)
            .filter(|id| {
                map.bindings(id)
                    .iter()
                    .any(|other| map.layer().same_press(*other, bound))
            })
            .collect();
        assert!(
            sharing.is_empty(),
            "{platform:?}: {sharing:?} share {TOGGLE}'s chord"
        );
    }
}

fn commands(entries: &[MenuEntry]) -> Vec<String> {
    entries
        .iter()
        .flat_map(|entry| match entry {
            MenuEntry::Item(item) => vec![item.key.to_string()],
            MenuEntry::Submenu(sub) => commands(&sub.children),
            _ => Vec::new(),
        })
        .collect()
}

#[gpui::test]
fn the_windows_and_linux_app_menu_offers_browser_layout_with_the_toggle_hint(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let state = browser.state();
    let window = state
        .window(browser.window.as_str())
        .map(|window| window.as_ref().clone())
        .expect("window");
    let menu = app_menu(&state, &window);
    let listed = commands(&menu);
    for command in [
        Command::NewTab,
        Command::NewWindow,
        Command::NewIncognitoWindow,
        Command::OpenSettings,
        Command::ShowHistory,
        Command::Downloads,
        Command::ManageExtensions,
        Command::Quit,
    ] {
        assert!(
            listed.iter().any(|id| id == command.id()),
            "{} is missing from {listed:?}",
            command.id()
        );
    }
    let Some(MenuEntry::Submenu(layout)) = find(&menu, &["Browser Layout"]) else {
        panic!("the app menu has Browser Layout");
    };
    let item = |key: &str| {
        layout
            .children
            .iter()
            .find_map(|entry| match entry {
                MenuEntry::Item(item) if item.key.as_ref() == key => Some(item.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("Browser Layout lists {key}"))
    };
    let hint = crate::keybindings::hint(&state, TOGGLE).expect("the toggle has a shortcut");
    assert!(item("layout:sidebarLeft").checked);
    assert_eq!(item("layout:top").shortcut.as_deref(), Some(hint.as_str()));
    assert!(
        item("layout:top")
            .msgs
            .contains(&Msg::Command(SharedString::from("setTabLayout:top")))
    );
}

#[gpui::test]
fn settings_shortcuts_list_the_layout_toggle_and_other_hidden_menu_commands(
    cx: &mut TestAppContext,
) {
    cx.update(bind_global_keybindings);
    let host = MockUiHost::fresh();
    host.open_window(WindowKind::Main, Some("https://example.com"))
        .expect("a main window");
    let shared: Arc<dyn UiHost> = host;
    let handle = settings_window(cx, shared);
    cx.run_until_parked();
    handle.read_view(cx, |view, _| {
        let rows = crate::settings::panes::shortcut_entries(view);
        let platform = Platform::current();
        let map = view.state.shortcut_map(platform);
        let row = rows
            .iter()
            .find(|row| row.id.as_ref() == TOGGLE)
            .expect("Settings › Shortcuts lists Show Tabs in Sidebar");
        assert_eq!(row.title.as_ref(), "Show Tabs in Sidebar");
        assert_eq!(
            row.shown,
            map.primary(TOGGLE).expect("bound").format(platform)
        );
        if platform.is_mac() {
            assert_eq!(row.menu, "View");
            assert_eq!(row.submenu, "Browser Layout");
        }
        for hidden in [
            Command::EmailPageLocation,
            Command::MoveTabUp,
            Command::MoveTabDown,
        ] {
            assert!(
                rows.iter().any(|row| row.id.as_ref() == hidden.id()),
                "Settings › Shortcuts lists {}",
                hidden.id()
            );
        }
        assert!(COMMANDS.iter().any(|spec| spec.command.id() == TOGGLE));
    });
}
