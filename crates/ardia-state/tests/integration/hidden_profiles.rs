use crate::common::{T0, World, check_invariants, reloaded};
use ardia_state::actions::{Action, ActionError, Outcome, ProfilePatch};
use ardia_state::ids::ProfileId;

fn set_hidden(w: &mut World, profile: &ProfileId, hidden: bool) -> Result<Outcome, ActionError> {
    w.try_act(Action::UpdateProfile {
        profile: profile.clone(),
        patch: ProfilePatch {
            hidden: Some(hidden),
            ..ProfilePatch::default()
        },
    })
}

#[test]
fn a_hidden_profile_is_saved_and_one_profile_always_stays_shown() {
    let mut w = World::new();
    w.open();
    let personal = w.default_profile();
    let work = w.create_profile("Work");
    let home = w.create_profile("Home");
    set_hidden(&mut w, &work, true).expect("Work hides");

    let saved = w.state.to_session_value();
    assert_eq!(saved["profiles"][work.as_str()]["hidden"], true);
    assert!(saved["profiles"][home.as_str()].get("hidden").is_none());
    let back = reloaded(&w.state, T0);
    assert!(back.profile_hidden(&work) && !back.profile_hidden(&home));
    assert_eq!(
        *back.profile_order,
        vec![personal.clone(), work.clone(), home.clone()]
    );

    set_hidden(&mut w, &home, true).expect("Home hides while Personal is shown");
    assert!(
        set_hidden(&mut w, &personal, true).is_err(),
        "the last shown profile can't be hidden"
    );
    assert!(!w.state.profile_hidden(&personal));

    w.act(Action::DeleteProfile {
        profile: personal.clone(),
    });
    assert!(
        !w.state.profile_hidden(&work),
        "deleting the last shown profile shows the next one"
    );
    assert!(w.state.profile_hidden(&home));
    check_invariants(&w.state);
}
