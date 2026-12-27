use ardia_state::actions::{Action, NewTab, ProfilePatch};
use ardia_state::model::TabPin;
use ardia_state::{ProfileId, TabId, WindowId};

use super::rebase_tests::{create_profile, default_profile, pinned_set};
use super::tests::{Mac, mac, open_win, pstr, tmp};

const MAIL: &str = "https://mail.example/";
const NEWS: &str = "https://news.example/";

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

fn pin_page(m: &Mac, window: WindowId, url: &str, pin: TabPin) -> TabId {
    let tab = NewTab {
        url: Some(url.into()),
        ..NewTab::default()
    };
    let made = m.store.dispatch(Action::NewTab { window, tab }).unwrap();
    let id = made.tab.unwrap();
    let tab = id.clone();
    edit(
        m,
        Action::SetPin {
            tab,
            pin: Some(pin),
        },
    );
    id
}

fn window_on_only_mail(m: &Mac, pin: TabPin) -> (WindowId, TabId) {
    let win = open_win(&m.store, &default_profile(), None);
    let mail = pin_page(m, win.clone(), MAIL, pin);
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
    let mut lost = Vec::new();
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
        pin_page(&a, kept.clone(), NEWS, TabPin::Row);
        both();
        assert!(pinned_set(&a.store, &work).contains(MAIL), "{case}");
        let there = pinned_set(&b.store, &home);
        assert!(there.contains(NEWS), "{case}: a later pin arrives");
        if !there.contains(MAIL) {
            lost.push(format!("{case}: the other device"));
        }
        let s = a.store.snapshot();
        let mut here = s.windows[&kept].tab_ids.iter().map(|t| &s.tabs[t]);
        if !here.any(|t| t.profile_id == home && t.pin.is_some() && t.pin_home() == MAIL) {
            lost.push(format!("{case}: the other window"));
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

#[test]
fn a_tab_opened_behind_in_another_profile_keeps_a_shared_top_app_on_both_devices() {
    let mut wrong = Vec::new();
    for there_shares in [true, false] {
        for unpin in ["never", "before", "after"] {
            let case = format!("the other device shares {there_shares}, unpinned {unpin}");
            let (folder, a, b) = (tmp(), mac("pc-a"), mac("pc-b"));
            let home = default_profile();
            let work = create_profile(&a.store, "Work");
            share_top_apps(&a, &work);
            let (win, mail) = window_on_only_mail(&a, TabPin::TILE);
            let path = pstr(folder.path());
            a.engine.turn_on(&path).unwrap();
            a.cycles(2);
            let work_there = create_profile(&b.store, "Work");
            if there_shares {
                share_top_apps(&b, &work_there);
            }
            b.engine.enter_phrase(&path, &a.words()).unwrap();
            let both = || {
                for _ in 0..4 {
                    b.cycles(1);
                    a.cycles(1);
                }
            };
            both();
            open_win(&b.store, &home, None);
            open_win(&b.store, &work_there, None);
            both();
            let places = [
                ("here, Personal", &a, &home),
                ("here, Work", &a, &work),
                ("there, Personal", &b, &home),
                ("there, Work", &b, &work_there),
            ];
            let holding = || {
                let has =
                    |(_, m, p): &(&str, &Mac, &ProfileId)| pinned_set(&m.store, p).contains(MAIL);
                let held = places.iter().filter(|place| has(place));
                held.map(|(name, ..)| *name).collect::<Vec<_>>()
            };
            assert_eq!(holding().len(), 4, "{case}: Mail is everywhere first");
            let unpin_mail = || {
                let tab = mail.clone();
                edit(&a, Action::SetPin { tab, pin: None });
                both();
            };
            if unpin == "before" {
                unpin_mail();
            }
            let tab = NewTab {
                url: Some(NEWS.into()),
                profile: Some(work.clone()),
                background: true,
                ..NewTab::default()
            };
            edit(&a, Action::NewTab { window: win, tab });
            both();
            if unpin == "after" && holding().len() == 4 {
                unpin_mail();
            }
            let want = if unpin == "never" { 4 } else { 0 };
            if holding().len() != want {
                wrong.push(format!("{case}: Mail is pinned in {:?}", holding()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_shared_top_app_moved_to_another_profile_stays_one_on_both_devices() {
    let mut wrong = Vec::new();
    for keeps in [false, true] {
        for background in [false, true] {
            let case = format!("another tab stays {keeps}, background {background}");
            let (folder, a, b) = (tmp(), mac("pc-a"), mac("pc-b"));
            let home = default_profile();
            let work = create_profile(&a.store, "Work");
            share_top_apps(&a, &work);
            let (win, mail) = window_on_only_mail(&a, TabPin::TILE);
            if keeps {
                let tab = NewTab {
                    url: Some(NEWS.into()),
                    background: true,
                    ..NewTab::default()
                };
                edit(&a, Action::NewTab { window: win, tab });
            }
            let path = pstr(folder.path());
            a.engine.turn_on(&path).unwrap();
            a.cycles(2);
            let work_there = create_profile(&b.store, "Work");
            share_top_apps(&b, &work_there);
            b.engine.enter_phrase(&path, &a.words()).unwrap();
            let both = || {
                for _ in 0..4 {
                    b.cycles(1);
                    a.cycles(1);
                }
            };
            both();
            open_win(&b.store, &home, None);
            open_win(&b.store, &work_there, None);
            both();
            let holding = || {
                let has = |m: &Mac, p: &ProfileId| {
                    let s = m.store.snapshot();
                    let shown = s.tabs.values().filter(|t| t.profile_id == *p);
                    let pinned = shown.filter(|t| t.pin.is_some() && t.pin_home() == MAIL);
                    let aside = s.persisted.parked_pins.get(p).into_iter();
                    let aside = aside.flat_map(|park| &park.tabs);
                    pinned.count() + aside.filter(|t| t.snapshot.url == MAIL).count()
                };
                [
                    has(&a, &home),
                    has(&a, &work),
                    has(&b, &home),
                    has(&b, &work_there),
                ]
            };
            assert_eq!(holding(), [1; 4], "{case}: Mail is once everywhere first");
            edit(
                &a,
                Action::MoveTabsToProfile {
                    tabs: vec![mail],
                    profile: work.clone(),
                    before: None,
                    background,
                },
            );
            both();
            if holding() != [1; 4] {
                wrong.push(format!("{case}: {:?}", holding()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
