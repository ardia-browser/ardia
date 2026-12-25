use ardia_state::actions::ProfilePatch;
use ardia_state::platform::Platform;
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, ProfileId};
use gpui::{Modifiers, MouseButton, NavigationDirection, TestAppContext};

use super::support::{
    Browser, FRAME, SteppedClock, click_selector, dot_selector, leak, open_settings, profile_of,
    row_selector, send_settings_command, shown,
};
use super::theme_layout::{swipe_past_the_first_space, wear};
use crate::UiHost;

const FORWARD: MouseButton = MouseButton::Navigate(NavigationDirection::Forward);

fn press_forward(browser: &Browser, cx: &mut TestAppContext) {
    let at = browser.drawn(cx, "sidebar").center();
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    visual.simulate_mouse_down(at, FORWARD, Modifiers::none());
    visual.simulate_mouse_up(at, FORWARD, Modifiers::none());
    visual.run_until_parked();
    browser.redraw(cx);
}

fn set_hidden(browser: &Browser, cx: &mut TestAppContext, profile: &ProfileId, hidden: bool) {
    browser.act(
        cx,
        Action::UpdateProfile {
            profile: profile.clone(),
            patch: ProfilePatch {
                hidden: Some(hidden),
                ..ProfilePatch::default()
            },
        },
    );
    browser.redraw(cx);
}

fn dots(browser: &Browser, cx: &mut TestAppContext) -> Vec<ProfileId> {
    let order = browser.state().profile_order.clone();
    order
        .iter()
        .filter(|id| browser.bounds(cx, dot_selector(id)).is_some())
        .cloned()
        .collect()
}

#[gpui::test]
fn a_hidden_profile_leaves_the_switcher_next_profile_and_its_number(cx: &mut TestAppContext) {
    let browser = Browser::open_on(cx, Platform::Mac);
    browser.create_profile(cx, "Work", None);
    browser.create_profile(cx, "Home", None);
    let order = browser.state().profile_order.clone();
    let (personal, work, home) = (order[0].clone(), order[1].clone(), order[2].clone());
    set_hidden(&browser, cx, &work, true);

    assert_eq!(dots(&browser, cx), vec![personal.clone(), home.clone()]);
    browser.keys(cx, "ctrl-2");
    assert_eq!(profile_of(&browser), home, "⌃2 is the second shown profile");
    browser.run(cx, "nextProfile");
    assert_eq!(profile_of(&browser), personal, "Next Profile skips it");

    browser.switch_profile(cx, &work);
    browser.redraw(cx);
    assert_eq!(
        dots(&browser, cx),
        vec![personal.clone(), work.clone(), home.clone()],
        "the window showing it keeps its dot"
    );
    browser.run(cx, "nextProfile");
    assert_eq!(profile_of(&browser), home);
    assert_eq!(dots(&browser, cx), vec![personal.clone(), home.clone()]);

    set_hidden(&browser, cx, &work, false);
    assert_eq!(dots(&browser, cx), vec![personal, work.clone(), home]);
    browser.keys(cx, "ctrl-2");
    assert_eq!(profile_of(&browser), work, "shown again, it takes ⌃2 back");
}

#[gpui::test]
fn leaving_a_hidden_profile_never_shows_the_profile_after_the_next_one(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.create_profile(cx, "Work", None);
    browser.create_profile(cx, "Home", None);
    let order = browser.state().profile_order.clone();
    let tabs: Vec<_> = order
        .iter()
        .map(|profile| {
            browser.switch_profile(cx, profile);
            browser.new_tab(cx, &format!("https://{profile}.test/"))
        })
        .collect();
    browser.switch_profile(cx, &order[0]);
    browser.settle_rows(cx);
    set_hidden(&browser, cx, &order[0], true);

    press_forward(&browser, cx);
    assert_eq!(profile_of(&browser), order[1]);
    for frame in 0..30 {
        assert!(
            browser.bounds(cx, row_selector(&tabs[2])).is_none(),
            "frame {frame} shows the third profile"
        );
        crate::sidebar::motion_clock::advance(FRAME);
        cx.executor().advance_clock(FRAME);
        browser.redraw(cx);
    }
    assert!(browser.bounds(cx, row_selector(&tabs[1])).is_some());
}

#[gpui::test]
fn the_library_opens_from_the_first_shown_profile_when_the_one_before_it_is_hidden(
    cx: &mut TestAppContext,
) {
    let _clock = SteppedClock::start();
    let _look = wear(serde_json::json!({"layout": {"library": "swipe"}}));
    let browser = Browser::open(cx);
    browser.create_profile(cx, "Work", None);
    browser.create_profile(cx, "Home", None);
    let order = browser.state().profile_order.clone();
    browser.switch_profile(cx, &order[1]);
    let tab = browser.new_tab(cx, "https://work.test/");
    set_hidden(&browser, cx, &order[0], true);
    browser.settle_rows(cx);
    let sidebar = browser.drawn(cx, "sidebar");
    let row = browser.drawn(cx, row_selector(&tab));
    assert!(row.left() >= sidebar.left() && row.right() <= sidebar.right());

    swipe_past_the_first_space(&browser, cx);
    assert_eq!(profile_of(&browser), order[1], "the hidden one is skipped");
    let library = browser.drawn(cx, "sidebar-library");
    assert_eq!(library.left(), sidebar.left());

    browser.click(cx, "sidebar-library-back");
    browser.settle_rows(cx);
    assert!(browser.bounds(cx, "sidebar-library").is_none());
    assert_eq!(browser.drawn(cx, row_selector(&tab)), row);
}

#[gpui::test]
fn a_mouse_button_bound_to_a_hidden_profile_does_not_page_the_sidebar(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.create_profile(cx, "Work", None);
    browser.create_profile(cx, "Home", None);
    let shown_first = profile_of(&browser);
    let work = browser.state().profile_order[1].clone();
    let bindings = serde_json::json!({ format!("switchProfile:{work}"): ["mouse:5"] });
    browser.patch(cx, SettingsPatch::new().set("mouseShortcuts", bindings));
    set_hidden(&browser, cx, &work, true);

    press_forward(&browser, cx);
    assert_eq!(profile_of(&browser), shown_first, "the shortcut keeps it");
}

#[gpui::test]
fn settings_hides_and_shows_a_profile_but_never_the_last_shown_one(cx: &mut TestAppContext) {
    let (host, handle) = open_settings(cx);
    host.dispatch(Action::CreateProfile {
        name: "Work".into(),
        color: None,
        icon: None,
    });
    cx.run_until_parked();
    let order = host.store().snapshot().profile_order.clone();
    let (personal, work) = (order[0].clone(), order[1].clone());
    let press_hide = |cx: &mut TestAppContext, profile: &ProfileId| {
        send_settings_command(cx, handle, &format!("settings:profile:{profile}"));
        handle
            .update(cx, |view, _, cx| view.reveal("profiles.hideProfile", cx))
            .expect("settings is open");
        cx.run_until_parked();
        click_selector(cx, handle.into(), "button:profiles.hideProfile");
    };

    press_hide(cx, &work);
    assert!(host.store().snapshot().profile_hidden(&work));
    assert!(
        shown(cx, handle.into(), leak(format!("profile-pill:{work}"))),
        "Settings still lists it"
    );

    press_hide(cx, &personal);
    assert!(
        !host.store().snapshot().profile_hidden(&personal),
        "the last shown profile stays shown"
    );

    press_hide(cx, &work);
    assert!(
        !host.store().snapshot().profile_hidden(&work),
        "Show Profile"
    );
}

#[gpui::test]
fn dragging_a_dot_past_a_hidden_profile_leaves_the_hidden_one_in_place(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    for name in ["Hidden", "Work", "Home"] {
        browser.create_profile(cx, name, None);
    }
    let order = browser.state().profile_order.to_vec();
    let [first, hidden, work, home] = order.as_slice() else {
        panic!("four profiles: {order:?}");
    };
    set_hidden(&browser, cx, hidden, true);

    let from = browser.drawn(cx, dot_selector(home)).center();
    let to = browser.drawn(cx, dot_selector(work)).center();
    let step = (to - from) / 4.0;
    let mut visual = browser.visual(cx);
    visual.simulate_mouse_move(from, None, Modifiers::none());
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for k in 1..=5 {
        visual.simulate_mouse_move(from + step * k as f32, MouseButton::Left, Modifiers::none());
    }
    visual.simulate_mouse_up(from + step * 5.0, MouseButton::Left, Modifiers::none());
    visual.run_until_parked();

    let moved = [first, hidden, home, work].map(ProfileId::clone);
    assert_eq!(browser.state().profile_order.to_vec(), moved);
}
