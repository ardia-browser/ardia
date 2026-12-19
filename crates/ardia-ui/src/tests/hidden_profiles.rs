use ardia_state::actions::ProfilePatch;
use ardia_state::platform::Platform;
use ardia_state::{Action, ProfileId};
use gpui::TestAppContext;

use super::support::{
    Browser, click_selector, dot_selector, leak, open_settings, profile_of, send_settings_command,
    shown,
};
use crate::UiHost;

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
