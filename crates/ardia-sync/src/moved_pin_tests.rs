use ardia_state::actions::{Action, NewTab, ProfilePatch};
use ardia_state::model::TabPin;
use ardia_state::{ProfileId, TabId, WindowId};

use super::rebase_tests::{create_profile, default_profile, pinned_set};
use super::tests::{Mac, mac, open_win, pstr, tmp};

const MAIL: &str = "https://mail.example/";

fn edit(m: &Mac, action: Action) {
    let before = m.store.snapshot();
    m.store.dispatch(action).unwrap();
    m.engine.note_pin_choices(&before, &m.store.snapshot());
}

fn share_top_apps(m: &Mac, with: &ProfileId) {
    let home = default_profile();
    edit(
        m,
        Action::ShareProfileData {
            profile: with.clone(),
            with: home.clone(),
        },
    );
    for profile in [home, with.clone()] {
        let patch = ProfilePatch {
            share_top_apps: Some(true),
            ..ProfilePatch::default()
        };
        edit(m, Action::UpdateProfile { profile, patch });
    }
}

fn window_on_only_mail(m: &Mac, pin: TabPin) -> (WindowId, TabId) {
    let win = open_win(&m.store, &default_profile(), None);
    let tab = NewTab {
        url: Some(MAIL.into()),
        ..NewTab::default()
    };
    let window = win.clone();
    let made = m.store.dispatch(Action::NewTab { window, tab }).unwrap();
    let mail = made.tab.unwrap();
    let tab = mail.clone();
    edit(
        m,
        Action::SetPin {
            tab,
            pin: Some(pin),
        },
    );
    let mut tabs = m.store.snapshot().windows[&win].tab_ids.to_vec();
    tabs.retain(|t| *t != mail);
    edit(
        m,
        Action::CloseTabs {
            tabs,
            last_closes_window: false,
        },
    );
    (win, mail)
}

#[test]
fn a_pin_moved_to_another_profile_stays_in_the_other_window_and_on_the_other_device() {
    for (pin, shared) in [
        (TabPin::TILE, true),
        (TabPin::TILE, false),
        (TabPin::Row, false),
    ] {
        let case = format!("{pin:?}, shared Top Apps {shared}");
        let (folder, a, b) = (tmp(), mac("pc-a"), mac("pc-b"));
        let home = default_profile();
        let work = create_profile(&a.store, "Work");
        if shared {
            share_top_apps(&a, &work);
        }
        let (_, mail) = window_on_only_mail(&a, pin);
        let kept = open_win(&a.store, &home, None);
        let path = pstr(folder.path());
        a.engine.turn_on(&path).unwrap();
        a.cycles(2);
        b.engine.enter_phrase(&path, &a.words()).unwrap();
        let both = || {
            for _ in 0..3 {
                b.cycles(1);
                a.cycles(1);
            }
        };
        both();
        open_win(&b.store, &home, None);
        both();
        assert!(pinned_set(&b.store, &home).contains(MAIL), "{case}");
        edit(
            &a,
            Action::MoveTabsToProfile {
                tabs: vec![mail],
                profile: work.clone(),
                before: None,
                background: false,
            },
        );
        both();
        let s = a.store.snapshot();
        let still = s.windows[&kept].tab_ids.iter().map(|t| &s.tabs[t]);
        let still = still.filter(|t| t.profile_id == home && t.pin.is_some());
        let still: Vec<&str> = still.map(|t| t.pin_home()).collect();
        assert_eq!(still, [MAIL], "{case}: the other window");
        assert!(pinned_set(&a.store, &work).contains(MAIL), "{case}");
        let there = pinned_set(&b.store, &home);
        assert!(there.contains(MAIL), "{case}: the other device");
    }
}
