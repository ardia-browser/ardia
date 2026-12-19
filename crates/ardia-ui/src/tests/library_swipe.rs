use std::time::Duration;

use ardia_state::model::TabLayout;
use ardia_state::settings::SettingsPatch;
use ardia_state::windows::WindowKind;
use ardia_state::{Action, PageUpdate, ProfileId};
use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext, point, px};

use super::support::Browser;
use crate::UiHost;
use crate::library::{EntryCause, LibraryMsg, Section};
use crate::msg::Msg;
use crate::sidebar::motion_clock;

const FRAME: Duration = Duration::from_millis(16);

fn swipe_event(
    at: gpui::Point<gpui::Pixels>,
    dx: f32,
    phase: gpui::ScrollPhase,
) -> gpui::ScrollEvent {
    gpui::ScrollEvent {
        position: at,
        delta: gpui::ScrollDelta::Pixels(point(px(dx), px(0.))),
        gesture_phase: phase,
        ..gpui::ScrollEvent::default()
    }
}

fn library_on(browser: &Browser, cx: &mut TestAppContext, on: bool) {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("sidebarLibrary", on),
            from_sync: false,
        },
    );
    browser.redraw(cx);
}

fn with_second_profile(browser: &Browser, cx: &mut TestAppContext) -> ProfileId {
    let home = profile_of(browser);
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
    browser.redraw(cx);
    home
}

fn profile_of(browser: &Browser) -> ProfileId {
    browser
        .state()
        .window(browser.window.as_str())
        .expect("window")
        .profile_id
        .clone()
}

fn frames(browser: &Browser, cx: &mut TestAppContext, n: usize) {
    for _ in 0..n {
        if motion_clock::stepped() {
            motion_clock::advance(FRAME);
        }
        browser.redraw(cx);
    }
}

fn swipe(browser: &Browser, cx: &mut TestAppContext, dx: f32) {
    let at = browser.bounds(cx, "sidebar").expect("the sidebar").center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_event(swipe_event(at, 0.0, gpui::ScrollPhase::Began));
    for _ in 0..12 {
        visual.simulate_event(swipe_event(at, dx, gpui::ScrollPhase::Changed));
    }
    visual.simulate_event(swipe_event(at, 0.0, gpui::ScrollPhase::Ended));
    visual.run_until_parked();
    browser.redraw(cx);
}

fn lead(browser: &Browser) -> f32 {
    crate::library::lead(browser.window.as_str(), motion_clock::now())
}

fn open(browser: &Browser) -> bool {
    crate::library::open(browser.window.as_str())
}

fn run(browser: &Browser, cx: &mut TestAppContext, id: &str) {
    browser
        .handle
        .update(cx, |view, window, cx| view.run_command(id, window, cx))
        .expect("the window is open");
    cx.run_until_parked();
}

fn send(browser: &Browser, cx: &mut TestAppContext, msg: LibraryMsg) {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.handle(Msg::Library(msg), window, cx)
        })
        .expect("the window is open");
    cx.run_until_parked();
}

fn rest(browser: &Browser, cx: &mut TestAppContext) {
    motion_clock::step_by_hand();
    frames(browser, cx, 90);
    motion_clock::run_freely();
}

#[gpui::test]
fn with_the_setting_off_a_swipe_back_from_the_first_profile_goes_nowhere(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    swipe(&browser, cx, 40.0);
    rest(&browser, cx);
    assert_eq!(profile_of(&browser), home);
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
    let floor = crate::sidebar::pager::with_pager(browser.window.as_str(), |pager| {
        (pager.has_lead(), pager.step(-1, false, 2))
    });
    assert_eq!(floor, (false, crate::sidebar::pager_lead::StepAction::Stay));
    assert!(browser.bounds(cx, "library").is_none());
}

#[gpui::test]
fn a_swipe_back_from_the_first_profile_opens_the_library_without_switching(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    let profiles = browser.state().profile_order.clone();
    swipe(&browser, cx, 40.0);
    rest(&browser, cx);
    assert!(open(&browser));
    assert!((lead(&browser) - 1.0).abs() < 1e-3);
    assert_eq!(profile_of(&browser), home);
    assert_eq!(browser.state().profile_order, profiles);
    let library = browser.bounds(cx, "library").expect("the library layer");
    assert!(f32::from(library.size.width) >= crate::library::RAIL_WIDTH + 240.0 - 0.5);
    let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar");
    assert!(sidebar.size.width >= library.size.width);
    swipe(&browser, cx, -40.0);
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
    assert_eq!(profile_of(&browser), home);
}

fn page_holds_focus(browser: &Browser, cx: &mut TestAppContext, tab: &ardia_state::TabId) -> bool {
    browser
        .handle
        .update(cx, |view, window, cx| {
            view.natives
                .focus_handle(tab, cx)
                .is_some_and(|handle| handle.is_focused(window))
        })
        .expect("the window is open")
}

fn page_frames(browser: &Browser, cx: &mut TestAppContext, count: usize) {
    for _ in 0..count {
        std::thread::sleep(FRAME);
        cx.executor().advance_clock(FRAME);
        cx.update_window(browser.handle.into(), |_, window, cx| {
            window.simulate_next_frame(cx);
        })
        .expect("the window is open");
        cx.run_until_parked();
    }
}

fn page_retry_frames() -> usize {
    (crate::window::browser_window::PAGE_FOCUS_RETRY.as_micros() / FRAME.as_micros()) as usize + 3
}

fn focused_page_with_library(cx: &mut TestAppContext) -> (Browser, ardia_state::TabId) {
    let browser = Browser::open(cx);
    library_on(&browser, cx, true);
    let tab = browser.new_tab(cx, "https://focus.test/page");
    browser.host.set_native_views(
        tab.clone(),
        Some(ardia_engine::NativeViewHandle(
            std::ptr::NonNull::<u8>::dangling().as_ptr().cast(),
        )),
        None,
    );
    browser.redraw(cx);
    browser.settle_rows(cx);
    std::thread::sleep(
        crate::window::browser_window::PAGE_FOCUS_RESTORE_WINDOW + Duration::from_millis(50),
    );
    page_frames(&browser, cx, page_retry_frames());
    assert!(
        page_holds_focus(&browser, cx, &tab),
        "the page has the keyboard"
    );
    (browser, tab)
}

#[gpui::test]
fn escape_from_the_page_closes_the_library_and_the_page_keeps_the_keyboard(
    cx: &mut TestAppContext,
) {
    let (browser, tab) = focused_page_with_library(cx);
    browser.click(cx, "library-button");
    rest(&browser, cx);
    assert!(open(&browser), "the button opens it");
    assert!(
        page_holds_focus(&browser, cx, &tab),
        "opening it leaves the keyboard with the page"
    );
    browser.keys(cx, "escape");
    rest(&browser, cx);
    assert!(!open(&browser), "Escape closes it");
    assert_eq!(lead(&browser), 0.0);
    page_frames(&browser, cx, 4);
    assert!(
        page_holds_focus(&browser, cx, &tab),
        "the page still has the keyboard"
    );
}

#[gpui::test]
fn escape_from_the_search_field_closes_the_library_and_gives_the_page_the_keyboard_back(
    cx: &mut TestAppContext,
) {
    let (browser, tab) = focused_page_with_library(cx);
    run(&browser, cx, "toggleLibrary");
    rest(&browser, cx);
    assert!(open(&browser));
    browser.click(cx, "library-search");
    assert!(
        !page_holds_focus(&browser, cx, &tab),
        "the search field takes the keyboard"
    );
    browser.keys(cx, "escape");
    rest(&browser, cx);
    assert!(!open(&browser), "Escape in an empty field closes it");
    assert_eq!(lead(&browser), 0.0);
    page_frames(&browser, cx, 4);
    assert!(
        page_holds_focus(&browser, cx, &tab),
        "the page that had the keyboard gets it back"
    );
}

#[gpui::test]
fn the_command_and_the_button_each_open_then_close(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    library_on(&browser, cx, true);
    run(&browser, cx, "toggleLibrary");
    assert!(open(&browser));
    run(&browser, cx, "toggleLibrary");
    assert!(!open(&browser));
    send(&browser, cx, LibraryMsg::Toggle(EntryCause::Button));
    assert!(open(&browser));
    send(&browser, cx, LibraryMsg::Toggle(EntryCause::Button));
    assert!(!open(&browser));
    rest(&browser, cx);
    assert_eq!(lead(&browser), 0.0);
}

#[gpui::test]
fn the_command_does_nothing_while_the_setting_is_off(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    run(&browser, cx, "toggleLibrary");
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
}

fn open_and_rest(browser: &Browser, cx: &mut TestAppContext) {
    library_on(browser, cx, true);
    run(browser, cx, "toggleLibrary");
    rest(browser, cx);
    assert!((lead(browser) - 1.0).abs() < 1e-3);
}

#[gpui::test]
fn turning_the_setting_off_closes_it_at_once(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    open_and_rest(&browser, cx);
    motion_clock::step_by_hand();
    library_on(&browser, cx, false);
    let closed = lead(&browser);
    motion_clock::run_freely();
    assert_eq!(closed, 0.0);
    assert!(!open(&browser));
    assert!(browser.bounds(cx, "library").is_none());
}

#[gpui::test]
fn top_tabs_close_it_at_once(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    open_and_rest(&browser, cx);
    motion_clock::step_by_hand();
    browser.act(
        cx,
        Action::SetTabLayout {
            window: Some(browser.window.clone()),
            layout: TabLayout::Top,
        },
    );
    browser.redraw(cx);
    let closed = lead(&browser);
    motion_clock::run_freely();
    assert_eq!(closed, 0.0);
    assert!(!open(&browser));
}

#[gpui::test]
fn a_page_going_full_screen_closes_it_at_once(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    open_and_rest(&browser, cx);
    motion_clock::step_by_hand();
    browser.act(
        cx,
        Action::UpdatePage {
            tab: browser.active(),
            update: PageUpdate {
                fullscreen: Some(true),
                ..PageUpdate::default()
            },
        },
    );
    browser.redraw(cx);
    let closed = lead(&browser);
    motion_clock::run_freely();
    assert_eq!(closed, 0.0);
    assert!(!open(&browser));
}

#[test]
fn little_ardia_has_no_library() {
    let host = crate::mock::MockUiHost::fresh();
    let window = host
        .open_window(WindowKind::LittleArdia, Some("https://example.com/"))
        .expect("a little window");
    host.store()
        .dispatch(Action::UpdateSettings {
            patch: SettingsPatch::new().set("sidebarLibrary", true),
            from_sync: false,
        })
        .expect("the setting changes");
    let state = host.store().snapshot();
    assert!(state.settings.sidebar_library);
    assert!(!crate::library::available(&state, window.as_str()));
}

#[gpui::test]
fn a_private_window_opens_it_by_command_but_never_by_swipe(cx: &mut TestAppContext) {
    let browser = Browser::open_kind(cx, WindowKind::Incognito, |_| {});
    library_on(&browser, cx, true);
    let id = browser.window.as_str().to_owned();
    assert!(!crate::library::swipe_reachable(&browser.state(), &id));
    swipe(&browser, cx, 40.0);
    rest(&browser, cx);
    assert!(!open(&browser));
    run(&browser, cx, "toggleLibrary");
    rest(&browser, cx);
    assert!(open(&browser));
    send(&browser, cx, LibraryMsg::Section(Section::Profiles));
    let shown = browser.view(cx, |view| view.ui.library.shown_section(true));
    assert_eq!(shown, Section::Media);
    assert!(!crate::library::sections_for(true).contains(&Section::Profiles));
}

#[gpui::test]
fn the_sidebar_resizes_at_most_once_a_frame_while_it_morphs(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    library_on(&browser, cx, true);
    rest(&browser, cx);
    let before = crate::library::layout::morph_resizes();
    motion_clock::step_by_hand();
    run(&browser, cx, "toggleLibrary");
    let mut drawn: u64 = 0;
    while (lead(&browser) - 1.0).abs() > 1e-3 && drawn < 120 {
        frames(&browser, cx, 1);
        drawn += 1;
    }
    run(&browser, cx, "toggleLibrary");
    while lead(&browser) > 0.0 && drawn < 240 {
        frames(&browser, cx, 1);
        drawn += 1;
    }
    motion_clock::run_freely();
    let resized = crate::library::layout::morph_resizes() - before;
    assert!(
        drawn > 4,
        "the morph animates over several frames ({drawn})"
    );
    assert!(resized > 0, "the sidebar grew and shrank");
    assert!(
        resized <= drawn + 2,
        "{resized} resizes over {drawn} frames"
    );
}

fn own_frames(browser: &Browser, cx: &mut TestAppContext, n: usize) -> usize {
    let mut asked = 0;
    for _ in 0..n {
        motion_clock::advance(FRAME);
        asked += cx
            .update_window(browser.handle.into(), |_, window, cx| {
                window.simulate_next_frame(cx)
            })
            .expect("the window is open");
        cx.run_until_parked();
    }
    asked
}

fn sidebar_width(browser: &Browser, cx: &mut TestAppContext) -> f32 {
    f32::from(
        browser
            .bounds(cx, "sidebar")
            .expect("the sidebar")
            .size
            .width,
    )
}

#[gpui::test]
fn the_morph_draws_its_own_frames_until_it_rests(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    library_on(&browser, cx, true);
    rest(&browser, cx);
    let closed = sidebar_width(&browser, cx);
    motion_clock::step_by_hand();
    run(&browser, cx, "toggleLibrary");
    let asked = own_frames(&browser, cx, 60);
    let opened = sidebar_width(&browser, cx);
    assert!(asked > 4, "the opening asks for its own frames ({asked})");
    assert!((lead(&browser) - 1.0).abs() < 1e-3);
    assert!(opened > closed, "{opened} after opening from {closed}");
    assert_eq!(
        own_frames(&browser, cx, 2),
        0,
        "an open library stops asking"
    );
    run(&browser, cx, "toggleLibrary");
    let asked = own_frames(&browser, cx, 60);
    motion_clock::run_freely();
    assert!(asked > 4, "the closing asks for its own frames ({asked})");
    assert_eq!(lead(&browser), 0.0);
    assert_eq!(sidebar_width(&browser, cx), closed);
}

#[gpui::test]
fn a_closed_window_keeps_no_library_state(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    open_and_rest(&browser, cx);
    let id = browser.window.clone();
    assert!(crate::window::forget::kept_named(id.as_str(), "pager::PAGERS") > 0);
    browser.act(cx, Action::CloseWindow { window: id.clone() });
    cx.run_until_parked();
    let left: Vec<_> = cx
        .update(|cx| crate::window::forget::kept_for(&id, cx))
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[gpui::test]
fn quitting_closes_every_library_without_animating(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    open_and_rest(&browser, cx);
    assert_eq!(crate::library::hide_for_quit(), 1);
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
}

fn stamped(
    at: gpui::Point<gpui::Pixels>,
    dx: f32,
    phase: gpui::ScrollPhase,
    ms: u64,
) -> gpui::ScrollEvent {
    gpui::ScrollEvent {
        timestamp: Some(Duration::from_millis(1_000 + ms)),
        ..swipe_event(at, dx, phase)
    }
}

fn swipe_path(browser: &Browser, cx: &mut TestAppContext, steps: &[f32], hold_ms: u64) {
    let at = browser.bounds(cx, "sidebar").expect("the sidebar").center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_event(stamped(at, 0.0, gpui::ScrollPhase::Began, 0));
    let mut ms = 0;
    for dx in steps {
        ms += 16;
        visual.simulate_event(stamped(at, *dx, gpui::ScrollPhase::Changed, ms));
    }
    ms += hold_ms;
    visual.simulate_event(stamped(at, 0.0, gpui::ScrollPhase::Changed, ms));
    visual.simulate_event(stamped(at, 0.0, gpui::ScrollPhase::Ended, ms + 16));
    visual.run_until_parked();
    browser.redraw(cx);
}

#[gpui::test]
fn a_space_swipe_ticks_once_when_the_space_lands(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    let before = crate::primitives::haptics::space_switch_ticks();
    swipe(&browser, cx, -40.0);
    rest(&browser, cx);
    assert_ne!(profile_of(&browser), home);
    assert_eq!(crate::primitives::haptics::space_switch_ticks() - before, 1);
}

#[gpui::test]
fn swiping_into_the_library_ticks_once_when_it_lands(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    let before = crate::primitives::haptics::space_switch_ticks();
    swipe(&browser, cx, 40.0);
    rest(&browser, cx);
    assert!(open(&browser));
    assert_eq!(crate::primitives::haptics::space_switch_ticks() - before, 1);
}

#[gpui::test]
fn a_swipe_reversed_before_lifting_leaves_the_library_shut(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    let before = crate::primitives::haptics::space_switch_ticks();
    let mut there_and_back = vec![30.0; 12];
    there_and_back.extend([-30.0; 12]);
    swipe_path(&browser, cx, &there_and_back, 300);
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
    assert_eq!(profile_of(&browser), home);
    assert_eq!(
        crate::primitives::haptics::space_switch_ticks() - before,
        0,
        "a swipe that never lands ticks nothing"
    );
}

#[gpui::test]
fn a_short_drag_that_stays_near_home_springs_back_shut(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    swipe_path(&browser, cx, &[4.0; 3], 300);
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
    assert_eq!(profile_of(&browser), home);
}

#[gpui::test]
fn swiping_back_out_of_an_open_library_lands_on_the_first_space_not_the_second(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    open_and_rest(&browser, cx);
    swipe(&browser, cx, -80.0);
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(profile_of(&browser), home);
}

#[gpui::test]
fn a_swipe_while_the_library_closes_takes_it_over(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    with_second_profile(&browser, cx);
    open_and_rest(&browser, cx);
    motion_clock::step_by_hand();
    run(&browser, cx, "toggleLibrary");
    frames(&browser, cx, 3);
    let mid = lead(&browser);
    motion_clock::run_freely();
    assert!(mid > 0.0 && mid < 1.0, "caught mid-close at {mid}");
    swipe(&browser, cx, 40.0);
    rest(&browser, cx);
    assert!(open(&browser));
    assert!((lead(&browser) - 1.0).abs() < 1e-3);
}

fn swipe_at(browser: &Browser, cx: &mut TestAppContext, at: gpui::Point<gpui::Pixels>, dx: f32) {
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_event(swipe_event(at, 0.0, gpui::ScrollPhase::Began));
    for _ in 0..12 {
        visual.simulate_event(swipe_event(at, dx, gpui::ScrollPhase::Changed));
    }
    visual.simulate_event(swipe_event(at, 0.0, gpui::ScrollPhase::Ended));
    visual.run_until_parked();
}

#[gpui::test]
fn a_swipe_over_the_panel_closes_the_library_on_its_own_frames(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    rest(&browser, cx);
    let closed = sidebar_width(&browser, cx);
    open_and_rest(&browser, cx);
    let panel = browser.bounds(cx, "library-panel").expect("the panel");
    let at = point(
        panel.origin.x + panel.size.width - px(12.),
        panel.center().y,
    );
    assert!(
        f32::from(at.x) > closed,
        "the swipe starts beyond the closed sidebar"
    );
    motion_clock::step_by_hand();
    swipe_at(&browser, cx, at, -20.0);
    own_frames(&browser, cx, 90);
    motion_clock::run_freely();
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
    assert_eq!(sidebar_width(&browser, cx), closed);
}

#[gpui::test]
fn a_quick_flick_opens_it_and_a_quick_flick_back_shuts_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    swipe_path(&browser, cx, &[18.0; 3], 0);
    rest(&browser, cx);
    assert!(open(&browser));
    assert!((lead(&browser) - 1.0).abs() < 1e-3);
    swipe_path(&browser, cx, &[-18.0; 3], 0);
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
    assert_eq!(profile_of(&browser), home);
}

#[gpui::test]
fn swipes_in_quick_succession_end_where_the_last_one_points(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    motion_clock::step_by_hand();
    for dx in [40.0, -40.0, 40.0, -40.0, 40.0] {
        swipe(&browser, cx, dx);
        frames(&browser, cx, 2);
    }
    frames(&browser, cx, 90);
    motion_clock::run_freely();
    assert!(open(&browser));
    assert!((lead(&browser) - 1.0).abs() < 1e-3);
    assert_eq!(profile_of(&browser), home);
}

fn three_spaces_on(browser: &Browser, cx: &mut TestAppContext, index: usize) -> Vec<ProfileId> {
    with_second_profile(browser, cx);
    browser.act(
        cx,
        Action::CreateProfile {
            name: "Play".into(),
            color: Some(ardia_theme::ProfileColor::Blue),
            icon: None,
        },
    );
    let order = browser.state().profile_order.to_vec();
    assert_eq!(order.len(), 3);
    browser.act(
        cx,
        Action::SwitchProfile {
            window: browser.window.clone(),
            profile: order[index].clone(),
        },
    );
    library_on(browser, cx, true);
    rest(browser, cx);
    assert_eq!(profile_of(browser), order[index]);
    order
}

#[gpui::test]
fn swipes_back_from_the_third_space_stop_at_the_first_without_opening_the_library(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let order = three_spaces_on(&browser, cx, 2);
    motion_clock::step_by_hand();
    for _ in 0..4 {
        swipe(&browser, cx, 40.0);
        frames(&browser, cx, 2);
        assert!(!open(&browser));
    }
    frames(&browser, cx, 90);
    motion_clock::run_freely();
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
    assert_eq!(profile_of(&browser), order[0]);
}

#[gpui::test]
fn a_fast_flick_from_the_second_space_lands_on_the_first_and_leaves_the_library_shut(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let order = three_spaces_on(&browser, cx, 1);
    motion_clock::step_by_hand();
    swipe_path(&browser, cx, &[90.0; 6], 0);
    for _ in 0..3 {
        frames(&browser, cx, 2);
        swipe_path(&browser, cx, &[90.0; 6], 0);
    }
    frames(&browser, cx, 90);
    motion_clock::run_freely();
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
    assert_eq!(profile_of(&browser), order[0]);
}

#[gpui::test]
fn a_new_swipe_once_the_first_space_rests_opens_the_library(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let order = three_spaces_on(&browser, cx, 1);
    swipe(&browser, cx, 40.0);
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(profile_of(&browser), order[0]);
    swipe(&browser, cx, 40.0);
    rest(&browser, cx);
    assert!(open(&browser));
    assert!((lead(&browser) - 1.0).abs() < 1e-3);
    assert_eq!(profile_of(&browser), order[0]);
}

#[gpui::test]
fn the_command_and_the_button_open_the_library_from_any_space(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let order = three_spaces_on(&browser, cx, 2);
    run(&browser, cx, "toggleLibrary");
    rest(&browser, cx);
    assert!(open(&browser));
    assert!((lead(&browser) - 1.0).abs() < 1e-3);
    run(&browser, cx, "toggleLibrary");
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(profile_of(&browser), order[2]);
    swipe(&browser, cx, 40.0);
    send(&browser, cx, LibraryMsg::Toggle(EntryCause::Button));
    rest(&browser, cx);
    assert!(open(&browser));
}

#[gpui::test]
fn a_sideways_scroll_over_the_page_neither_opens_nor_shuts_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    rest(&browser, cx);
    let page = browser
        .bounds(cx, "content-card")
        .expect("the content card")
        .center();
    swipe_at(&browser, cx, page, 40.0);
    browser.redraw(cx);
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
    assert_eq!(profile_of(&browser), home);
    open_and_rest(&browser, cx);
    let page = browser
        .bounds(cx, "content-card")
        .expect("the content card")
        .center();
    swipe_at(&browser, cx, page, -40.0);
    browser.redraw(cx);
    rest(&browser, cx);
    assert!(open(&browser));
    assert!((lead(&browser) - 1.0).abs() < 1e-3);
    assert_eq!(profile_of(&browser), home);
}

struct BlankPanel;

impl gpui::Render for BlankPanel {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::div()
    }
}

const DOCK_RAILS: [&str; 3] = ["dock-rail-left", "dock-rail-top", "dock-rail-bottom"];

fn dock_rails(browser: &Browser, cx: &mut TestAppContext) -> Vec<gpui::Bounds<gpui::Pixels>> {
    DOCK_RAILS
        .iter()
        .map(|rail| browser.bounds(cx, rail).expect("a dock rail"))
        .collect()
}

#[gpui::test]
fn docks_follow_the_morph_and_keep_their_size(cx: &mut TestAppContext) {
    use ardia_state::docks::DockEdge;
    let browser = Browser::open(cx);
    with_second_profile(&browser, cx);
    let handles: Vec<crate::chrome_slots::SlotHandle> = cx.update(|cx| {
        [DockEdge::Left, DockEdge::Top, DockEdge::Bottom]
            .into_iter()
            .map(|edge| {
                let view: gpui::AnyView = cx.new(|_| BlankPanel).into();
                crate::chrome_slots::register_dock_panel(
                    edge,
                    crate::chrome_slots::DockPanel {
                        id: format!("library-test.{}", edge.as_str()).into(),
                        title: "Dock".into(),
                        owner: "plugin:library-test".into(),
                        view,
                    },
                    cx,
                )
            })
            .collect()
    });
    library_on(&browser, cx, true);
    rest(&browser, cx);
    let closed = sidebar_width(&browser, cx);
    let before = dock_rails(&browser, cx);
    open_and_rest(&browser, cx);
    let growth = sidebar_width(&browser, cx) - closed;
    let during = dock_rails(&browser, cx);
    assert!(growth > 0.0, "the sidebar grew by {growth}");
    let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar");
    assert!(during[0].origin.x >= sidebar.origin.x + sidebar.size.width - px(0.5));
    for (now, was) in during.iter().zip(&before) {
        assert!((f32::from(now.origin.x - was.origin.x) - growth).abs() < 0.5);
        assert_eq!(now.size.height, was.size.height);
    }
    assert_eq!(during[0].size.width, before[0].size.width);
    swipe(&browser, cx, -40.0);
    rest(&browser, cx);
    assert!(!open(&browser));
    assert_eq!(dock_rails(&browser, cx), before);
    cx.update(|cx| {
        for handle in handles {
            handle.dispose(cx);
        }
    });
}

#[gpui::test]
fn a_closing_drag_keeps_the_sidebar_under_the_finger_until_it_lifts(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    rest(&browser, cx);
    let closed = sidebar_width(&browser, cx);
    open_and_rest(&browser, cx);
    let opened = sidebar_width(&browser, cx);
    let panel = browser.bounds(cx, "library-panel").expect("the panel");
    let at = point(
        panel.origin.x + panel.size.width - px(12.),
        panel.center().y,
    );
    motion_clock::step_by_hand();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_event(swipe_event(at, 0.0, gpui::ScrollPhase::Began));
    for _ in 0..12 {
        visual.simulate_event(swipe_event(at, -20.0, gpui::ScrollPhase::Changed));
        frames(&browser, cx, 1);
    }
    let held = lead(&browser);
    assert!(
        held < 0.5,
        "the drag pulled the library most of the way shut ({held})"
    );
    assert_eq!(sidebar_width(&browser, cx), opened);
    let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar");
    assert!(sidebar.origin.x + sidebar.size.width > at.x);
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_event(swipe_event(at, 0.0, gpui::ScrollPhase::Ended));
    let mut widths = vec![sidebar_width(&browser, cx)];
    for _ in 0..60 {
        frames(&browser, cx, 1);
        widths.push(sidebar_width(&browser, cx));
    }
    motion_clock::run_freely();
    assert!(!open(&browser));
    assert_eq!(widths.last().copied(), Some(closed));
    assert!(
        widths.windows(2).all(|w| w[1] <= w[0]),
        "the width only shrinks: {widths:?}"
    );
    let span = opened - closed;
    assert!(
        widths.windows(2).all(|w| w[0] - w[1] <= span * 0.5),
        "no jump: {widths:?}"
    );
}

#[gpui::test]
fn the_text_cursor_region_stops_short_of_the_search_row_buttons(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    open_and_rest(&browser, cx);
    send(&browser, cx, LibraryMsg::Section(Section::Media));
    rest(&browser, cx);
    let text = browser
        .bounds(cx, "library-search-text")
        .expect("the search text");
    let toggle = browser
        .bounds(cx, "library-view-toggle")
        .expect("the view toggle");
    assert!(text.right() <= toggle.left() + px(0.5));
    let row = browser
        .bounds(cx, "library-search")
        .expect("the search row");
    assert!(text.left() > row.left());
}

#[gpui::test]
fn the_rail_stays_whole_in_a_small_window(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_resize(gpui::size(px(640.0), px(480.0)));
    open_and_rest(&browser, cx);
    send(&browser, cx, LibraryMsg::Section(Section::Downloads));
    rest(&browser, cx);
    let rail = browser.bounds(cx, "library-rail").expect("the rail");
    let sidebar = browser.bounds(cx, "sidebar").expect("the sidebar");
    assert!(rail.left() >= sidebar.left() - px(0.5));
    assert!(rail.right() <= sidebar.right() + px(0.5));
    assert!((f32::from(rail.size.width) - crate::library::RAIL_WIDTH).abs() < 0.5);
}

fn library_with_files(browser: &Browser, cx: &mut TestAppContext) -> gpui::ScrollHandle {
    let folder = std::path::Path::new("/tmp/ardia-library-swipe-folder");
    browser
        .host
        .set_downloads(Some(crate::host::DownloadSettings {
            folder: folder.to_string_lossy().into_owned(),
            ask_where_to_save: false,
            managed: false,
        }));
    let mut listing = crate::host::FolderListing::with_status(crate::host::FolderStatus::Ok);
    listing.files = (0..60)
        .map(|at| crate::host::FolderFile {
            path: folder.join(format!("{at}.png")),
            name: format!("{at}.png"),
            size: 1_000,
            added_ms: 1_000 + at as i64,
            modified_ms: 1_000 + at as i64,
            kind: crate::host::FileMediaKind::Image,
        })
        .collect();
    browser.host.stage_folder_media(folder, listing);
    open_and_rest(browser, cx);
    let window = browser.window.as_str();
    crate::primitives::virtual_list::owned_scroll_handle(
        crate::library::panel::list_key(window, Section::Media),
        window,
    )
}

fn scroll_event(
    at: gpui::Point<gpui::Pixels>,
    (dx, dy): (f32, f32),
    gesture: gpui::ScrollPhase,
    momentum: gpui::ScrollPhase,
) -> gpui::ScrollEvent {
    gpui::ScrollEvent {
        position: at,
        delta: gpui::ScrollDelta::Pixels(point(px(dx), px(dy))),
        gesture_phase: gesture,
        momentum_phase: momentum,
        ..gpui::ScrollEvent::default()
    }
}

fn replay(
    browser: &Browser,
    cx: &mut TestAppContext,
    events: &[((f32, f32), gpui::ScrollPhase, gpui::ScrollPhase)],
) {
    let at = browser
        .bounds(cx, "library-panel")
        .expect("the panel")
        .center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    for (delta, gesture, momentum) in events {
        visual.simulate_event(scroll_event(at, *delta, *gesture, *momentum));
    }
    visual.run_until_parked();
}

#[gpui::test]
fn swiping_the_library_away_leaves_its_list_where_it_was(cx: &mut TestAppContext) {
    use gpui::ScrollPhase::{Began, Changed, Ended, None as Off};
    let browser = Browser::open(cx);
    with_second_profile(&browser, cx);
    let list = library_with_files(&browser, cx);
    let before = list.offset();
    let mut events = vec![((0.0, 0.0), Began, Off)];
    events.extend([((-30.0, 0.0), Changed, Off); 6]);
    events.extend([((-24.0, -2.0), Changed, Off); 3]);
    events.push(((0.0, 0.0), Ended, Off));
    events.push(((-20.0, -12.0), Off, Began));
    events.extend([((-10.0, -8.0), Off, Changed); 8]);
    events.push(((0.0, 0.0), Off, Ended));
    replay(&browser, cx, &events);
    assert_eq!(
        list.offset(),
        before,
        "neither the swipe nor its momentum scrolled the list"
    );
    rest(&browser, cx);
    assert!(!open(&browser));
}

#[gpui::test]
fn a_vertical_scroll_in_the_library_keeps_it_open_when_it_turns_sideways(cx: &mut TestAppContext) {
    use gpui::ScrollPhase::{Began, Changed, Ended, None as Off};
    let browser = Browser::open(cx);
    with_second_profile(&browser, cx);
    let list = library_with_files(&browser, cx);
    let before = list.offset().y;
    let mut events = vec![((0.0, 0.0), Began, Off)];
    events.extend([((0.0, -30.0), Changed, Off); 3]);
    events.extend([((-40.0, 0.0), Changed, Off); 8]);
    events.push(((0.0, 0.0), Ended, Off));
    replay(&browser, cx, &events);
    rest(&browser, cx);
    assert!(open(&browser));
    assert!(list.offset().y < before, "the list scrolled down");
}

#[gpui::test]
fn momentum_and_a_late_began_from_the_second_space_leave_the_library_shut(cx: &mut TestAppContext) {
    use gpui::ScrollPhase::{Began, Changed, Ended, None as Off};
    let browser = Browser::open(cx);
    let home = with_second_profile(&browser, cx);
    library_on(&browser, cx, true);
    let second = browser.state().profile_order[1].clone();
    browser.act(
        cx,
        Action::SwitchProfile {
            window: browser.window.clone(),
            profile: second,
        },
    );
    rest(&browser, cx);
    let at = browser.bounds(cx, "sidebar").expect("the sidebar").center();
    let mut visual = VisualTestContext::from_window(browser.handle.into(), cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    let send = |visual: &mut VisualTestContext, dx: f32, gesture, momentum| {
        visual.simulate_event(scroll_event(at, (dx, 0.0), gesture, momentum));
    };
    send(&mut visual, 0.0, Began, Off);
    for _ in 0..6 {
        send(&mut visual, 90.0, Changed, Off);
    }
    send(&mut visual, 0.0, Ended, Off);
    send(&mut visual, 60.0, Off, Began);
    for _ in 0..4 {
        send(&mut visual, 40.0, Off, Changed);
    }
    send(&mut visual, 0.0, Began, Off);
    for _ in 0..6 {
        send(&mut visual, 60.0, Changed, Off);
    }
    send(&mut visual, 0.0, Ended, Off);
    for _ in 0..4 {
        send(&mut visual, 30.0, Off, Changed);
    }
    send(&mut visual, 0.0, Off, Ended);
    for _ in 0..6 {
        send(&mut visual, 40.0, Off, Off);
    }
    visual.run_until_parked();
    rest(&browser, cx);
    assert_eq!(profile_of(&browser), home);
    assert!(!open(&browser));
    assert_eq!(lead(&browser), 0.0);
}

fn shown_page(browser: &Browser) -> f32 {
    crate::sidebar::pager::with_pager(browser.window.as_str(), |pager| {
        pager.shown(motion_clock::now()).page
    })
}

#[gpui::test]
fn a_quick_flick_from_the_first_space_slides_to_the_second_without_skipping(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let order = three_spaces_on(&browser, cx, 0);
    motion_clock::step_by_hand();
    swipe_path(&browser, cx, &[-90.0; 3], 0);
    let mut shown = vec![shown_page(&browser)];
    for _ in 0..60 {
        frames(&browser, cx, 1);
        shown.push(shown_page(&browser));
    }
    motion_clock::run_freely();
    assert_eq!(profile_of(&browser), order[1]);
    assert!(
        shown.iter().all(|page| *page < 1.1),
        "the pages went past the second space: {shown:?}"
    );
    assert!(
        shown.windows(2).all(|pair| (pair[1] - pair[0]).abs() < 0.5),
        "the pages jumped: {shown:?}"
    );
}
