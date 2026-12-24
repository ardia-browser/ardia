use crate::common::{T0, World};
use ardia_state::Action;
use ardia_state::ids::{ProfileId, WindowId};
use ardia_state::omnibox::picks::ChosenRow;
use ardia_state::omnibox::typed_redirects::TypedRedirects;

const PAGE: &str = "https://github.com/pingdotgg/t3code";

fn pick(w: &mut World, profile: &ProfileId) {
    for _ in 0..2 {
        let row = ChosenRow {
            text: "t3".into(),
            url: Some(PAGE.into()),
        };
        w.act(Action::RecordPick(profile.clone(), row));
    }
}

fn learned(w: &World, profile: &ProfileId) -> Option<String> {
    w.state
        .learned_pick(profile, "t3", T0)
        .map(|pick| pick.url.to_owned())
}

fn suggest_from_history(w: &mut World, on: bool) {
    w.set_setting("commandBarHistory", on);
}

#[test]
fn a_page_picked_twice_is_learned_and_survives_a_restart() {
    let mut w = World::new();
    let profile = w.default_profile();
    pick(&mut w, &profile);
    assert_eq!(learned(&w, &profile).as_deref(), Some(PAGE));
    let saved = w.state.typed_redirects.to_value();
    let read = TypedRedirects::from_value(saved.as_object().unwrap());
    assert_eq!(read, *w.state.typed_redirects);
}

#[test]
fn private_windows_and_history_suggestions_off_learn_and_show_nothing() {
    let mut w = World::new();
    let profile = w.default_profile();
    let private = ProfileId::incognito(&WindowId::new("w-private"), &profile);
    pick(&mut w, &private);
    suggest_from_history(&mut w, false);
    pick(&mut w, &profile);
    assert!(w.state.typed_redirects.is_empty());
    suggest_from_history(&mut w, true);
    pick(&mut w, &profile);
    assert_eq!(learned(&w, &private), None);
    suggest_from_history(&mut w, false);
    assert_eq!(learned(&w, &profile), None);
}

#[test]
fn removing_the_page_or_clearing_history_forgets_what_was_typed() {
    let mut w = World::new();
    let profile = w.default_profile();
    pick(&mut w, &profile);
    w.act(Action::RemoveHistory {
        profile: profile.clone(),
        url: PAGE.into(),
    });
    assert!(w.state.typed_redirects.is_empty());
    pick(&mut w, &profile);
    w.act(Action::ClearHistory {
        profile,
        since: None,
        until: i64::MAX - 1,
    });
    assert!(w.state.typed_redirects.is_empty());
}
