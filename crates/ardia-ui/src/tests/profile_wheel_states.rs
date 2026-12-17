use std::time::Duration;

use gpui::{Bounds, Modifiers, Pixels, Point, TestAppContext, point, px};

use super::support::Browser;
use crate::sidebar::{motion_clock, profile_wheel};
use ardia_state::model::TabLayout;
use ardia_state::windows::WindowKind;
use ardia_theme::ProfileColor;

const SETTLED: Duration = Duration::from_millis(900);

fn browser_with(cx: &mut TestAppContext, kind: WindowKind, names: &[&str]) -> Browser {
    motion_clock::step_by_hand();
    let browser = Browser::open_kind(cx, kind, |_| {});
    for name in names {
        browser.create_profile(cx, name, Some(ProfileColor::Green));
    }
    browser.redraw(cx);
    browser
}

fn with_profiles(cx: &mut TestAppContext, names: &[&str]) -> Browser {
    browser_with(cx, WindowKind::Main, names)
}

fn tick(browser: &Browser, cx: &mut TestAppContext, by: Duration) {
    motion_clock::advance(by);
    browser.redraw(cx);
}

fn settle(browser: &Browser, cx: &mut TestAppContext) {
    tick(browser, cx, SETTLED);
    tick(browser, cx, SETTLED);
}

fn point_at(browser: &Browser, cx: &mut TestAppContext, at: Point<Pixels>) {
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.run_until_parked();
}

fn click_at(browser: &Browser, cx: &mut TestAppContext, at: Point<Pixels>) {
    let mut visual = browser.visual(cx);
    visual.simulate_click(at, Modifiers::none());
    visual.run_until_parked();
}

fn open_wheel(browser: &Browser, cx: &mut TestAppContext) {
    let dots = browser.drawn(cx, "profile-switcher").center();
    point_at(browser, cx, dots);
    settle(browser, cx);
    assert!(
        wheel_drawn(browser, cx),
        "resting on the dots opens the wheel"
    );
}

fn wheel_drawn(browser: &Browser, cx: &mut TestAppContext) -> bool {
    browser.bounds(cx, "profile-wheel").is_some()
}

fn tile(browser: &Browser, cx: &mut TestAppContext, index: usize) -> Option<Bounds<Pixels>> {
    let selector: &'static str = Box::leak(format!("profile-wheel-tile-{index}").into_boxed_str());
    browser.bounds(cx, selector)
}

fn shown_profile(browser: &Browser) -> usize {
    let state = browser.state();
    let window = state.window(browser.window.as_str()).expect("window");
    state
        .profile_order
        .iter()
        .position(|p| *p == window.profile_id)
        .expect("a profile")
}

fn far_away(browser: &Browser, cx: &mut TestAppContext) -> Point<Pixels> {
    let sidebar = browser.drawn(cx, "sidebar");
    point(sidebar.right() + px(300.0), sidebar.top() + px(40.0))
}

#[gpui::test]
fn a_single_profile_draws_no_switcher_and_no_wheel(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &[]);
    assert!(browser.bounds(cx, "profile-switcher").is_none());
    let footer = browser.bounds(cx, "sidebar-footer");
    if let Some(footer) = footer {
        point_at(&browser, cx, footer.center());
        settle(&browser, cx);
    }
    assert!(!wheel_drawn(&browser, cx));
    motion_clock::run_freely();
}

#[gpui::test]
fn an_incognito_window_draws_no_switcher(cx: &mut TestAppContext) {
    let browser = browser_with(cx, WindowKind::Incognito, &["Work", "Home"]);
    assert!(browser.bounds(cx, "profile-switcher").is_none());
    assert!(!wheel_drawn(&browser, cx));
    motion_clock::run_freely();
}

#[gpui::test]
fn turning_profile_dots_off_hides_the_switcher(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home"]);
    assert!(browser.bounds(cx, "profile-switcher").is_some());
    browser.act(
        cx,
        ardia_state::Action::UpdateSettings {
            patch: ardia_state::settings::SettingsPatch::new().set("showProfileDots", false),
            from_sync: false,
        },
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "profile-switcher").is_none());
    motion_clock::run_freely();
}

#[gpui::test]
fn resting_on_the_dots_opens_the_wheel_but_passing_over_them_does_not(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home", "Play"]);
    let dots = browser.drawn(cx, "profile-switcher").center();
    let away = far_away(&browser, cx);

    point_at(&browser, cx, dots);
    tick(&browser, cx, Duration::from_millis(40));
    point_at(&browser, cx, away);
    settle(&browser, cx);
    assert!(
        !wheel_drawn(&browser, cx),
        "a pointer crossing the dots on its way elsewhere leaves the wheel shut"
    );

    point_at(&browser, cx, dots);
    tick(&browser, cx, Duration::from_millis(60));
    assert!(
        !wheel_drawn(&browser, cx),
        "still waiting for the pointer to rest"
    );
    tick(&browser, cx, Duration::from_millis(60));
    assert!(
        wheel_drawn(&browser, cx),
        "a resting pointer opens the wheel"
    );
    motion_clock::run_freely();
}

#[gpui::test]
fn clicking_a_dot_keeps_the_wheel_shut_until_the_pointer_leaves(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home", "Play"]);
    let dots = browser.drawn(cx, "profile-switcher").center();
    let away = far_away(&browser, cx);

    point_at(&browser, cx, dots);
    tick(&browser, cx, Duration::from_millis(40));
    click_at(&browser, cx, dots);
    settle(&browser, cx);
    assert!(
        !wheel_drawn(&browser, cx),
        "a pointer that clicked a dot stays on the dots without the wheel covering them"
    );

    point_at(&browser, cx, away);
    settle(&browser, cx);
    point_at(&browser, cx, dots);
    settle(&browser, cx);
    assert!(
        wheel_drawn(&browser, cx),
        "coming back to rest on the dots opens the wheel again"
    );
    motion_clock::run_freely();
}

#[gpui::test]
fn leaving_the_wheel_closes_it_after_a_beat(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home", "Play"]);
    open_wheel(&browser, cx);
    let away = far_away(&browser, cx);
    point_at(&browser, cx, away);
    tick(&browser, cx, Duration::from_millis(100));
    assert!(
        wheel_drawn(&browser, cx),
        "a brief slip off the wheel keeps it open"
    );
    settle(&browser, cx);
    assert!(!wheel_drawn(&browser, cx), "leaving for good closes it");
    motion_clock::run_freely();
}

#[gpui::test]
fn hovering_a_tile_lights_it_and_labels_it_alone(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home", "Play"]);
    open_wheel(&browser, cx);
    let first = tile(&browser, cx, 1).expect("tile 1");
    point_at(&browser, cx, first.center());
    settle(&browser, cx);
    let label = browser.drawn(cx, "profile-wheel-label");
    assert!(
        label.bottom() <= first.top() + px(1.0),
        "the label sits above its tile"
    );
    assert!(
        (label.center().x - first.center().x).abs() < px(2.0),
        "the label centers on its tile"
    );
    let grown = tile(&browser, cx, 1).expect("tile 1");
    assert!(grown.size.width >= first.size.width, "the lit tile swells");

    let second = tile(&browser, cx, 2).expect("tile 2");
    point_at(&browser, cx, second.center());
    settle(&browser, cx);
    let moved = browser.drawn(cx, "profile-wheel-label");
    assert!(
        (moved.center().x - second.center().x).abs() < px(4.0),
        "the label follows the pointer to the next tile"
    );
    motion_clock::run_freely();
}

#[gpui::test]
fn clicking_a_tile_switches_profile_and_closes_the_wheel(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home", "Play"]);
    assert_eq!(shown_profile(&browser), 0);
    open_wheel(&browser, cx);
    let target = tile(&browser, cx, 2).expect("tile 2").center();
    point_at(&browser, cx, target);
    tick(&browser, cx, Duration::from_millis(50));
    click_at(&browser, cx, target);
    settle(&browser, cx);
    assert_eq!(shown_profile(&browser), 2);
    let away = far_away(&browser, cx);
    point_at(&browser, cx, away);
    settle(&browser, cx);
    assert!(!wheel_drawn(&browser, cx));
    motion_clock::run_freely();
}

#[gpui::test]
fn clicking_the_active_tile_closes_the_wheel_without_switching(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home", "Play"]);
    open_wheel(&browser, cx);
    let active = tile(&browser, cx, 0).expect("tile 0").center();
    point_at(&browser, cx, active);
    tick(&browser, cx, Duration::from_millis(50));
    click_at(&browser, cx, active);
    settle(&browser, cx);
    assert_eq!(shown_profile(&browser), 0);
    let away = far_away(&browser, cx);
    point_at(&browser, cx, away);
    settle(&browser, cx);
    assert!(!wheel_drawn(&browser, cx));
    motion_clock::run_freely();
}

#[gpui::test]
fn faded_end_tiles_cannot_be_clicked(cx: &mut TestAppContext) {
    let names = [
        "Work", "Home", "Play", "Read", "Code", "Shop", "Bank", "Mail", "News", "Film", "Food",
    ];
    let browser = with_profiles(cx, &names);
    open_wheel(&browser, cx);
    let far = (1..12)
        .rev()
        .find_map(|index| tile(&browser, cx, index).map(|bounds| (index, bounds)))
        .expect("an end tile is drawn");
    point_at(&browser, cx, far.1.center());
    tick(&browser, cx, Duration::from_millis(50));
    click_at(&browser, cx, far.1.center());
    settle(&browser, cx);
    assert_eq!(
        shown_profile(&browser),
        0,
        "tile {} sits in the faded end and takes no click",
        far.0
    );
    motion_clock::run_freely();
}

#[gpui::test]
fn a_long_name_label_stays_inside_the_sidebar(cx: &mut TestAppContext) {
    let browser = with_profiles(
        cx,
        &[
            "Client: Northwind Traders quarterly design review",
            "Personal browsing and weekend errands",
        ],
    );
    open_wheel(&browser, cx);
    let sidebar = browser.drawn(cx, "sidebar");
    for index in [0, 2] {
        let at = tile(&browser, cx, index).expect("an end tile").center();
        point_at(&browser, cx, at);
        settle(&browser, cx);
        let label = browser.drawn(cx, "profile-wheel-label");
        assert!(
            label.left() >= sidebar.left() && label.right() <= sidebar.right(),
            "tile {index}'s label {label:?} stays inside the sidebar {sidebar:?}"
        );
    }
    motion_clock::run_freely();
}

#[gpui::test]
fn with_reduce_motion_the_wheel_appears_in_place_at_once(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home", "Play"]);
    cx.update(|cx| cx.set_reduce_motion(true));
    browser.redraw(cx);
    let dots = browser.drawn(cx, "profile-switcher").center();
    point_at(&browser, cx, dots);
    tick(&browser, cx, Duration::from_millis(100));
    let first = tile(&browser, cx, 2).expect("the wheel is open");
    settle(&browser, cx);
    let settled = tile(&browser, cx, 2).expect("still open");
    assert_eq!(
        first, settled,
        "no fan-out: tiles land in place on the first frame"
    );
    motion_clock::run_freely();
}

#[gpui::test]
fn the_page_blur_centers_on_the_dots_row(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home"]);
    let row = browser.drawn(cx, "profile-switcher");
    let center =
        profile_wheel::veil_center(browser.window.as_str()).expect("the dots were measured");
    let dot = browser.drawn(cx, "profile-dot-mark").center().y;
    assert!(
        (px(center) - dot).abs() < px(1.0),
        "the blur centers on the dots at {dot:?}, not {center} (row {row:?})"
    );
    motion_clock::run_freely();
}

#[gpui::test]
fn the_tab_strip_pill_fans_a_corner_wheel_below_and_left_of_it(cx: &mut TestAppContext) {
    let browser = with_profiles(cx, &["Work", "Home", "Play"]);
    browser.set_tab_layout(cx, TabLayout::Top);
    browser.redraw(cx);
    let pill = browser.drawn(cx, "profile-pill-wheel");
    point_at(&browser, cx, pill.center());
    settle(&browser, cx);
    assert!(
        wheel_drawn(&browser, cx),
        "resting on the pill opens the wheel"
    );
    for index in 0..3 {
        let at = tile(&browser, cx, index).expect("a corner tile").center();
        assert!(
            at.x <= pill.right() && at.y >= pill.bottom(),
            "tile {index} at {at:?} hangs below and left of the pill {pill:?}"
        );
    }
    motion_clock::run_freely();
}
