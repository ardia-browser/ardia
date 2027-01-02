use crate::common::{World, check_invariants, reloaded};
use state::actions::{Action, ProfilePatch};
use state::{BrowserState, IdGen, ProfileId};
use theme::{ProfileColor, ProfileTheme};

#[derive(Clone, Copy, Debug)]
enum Step {
    Create,
    Edit,
    Move,
    Default,
    Switch(usize),
    Delete,
    Undo,
    Reload,
}

fn step(w: &mut World, op: Step) {
    let before = w.state.clone();
    let mut order = (*before.profile_order).clone();
    let first = order[0].clone();
    let last = order.last().unwrap().clone();
    let mut default = ProfileId::new(&before.settings.default_profile_id);
    match op {
        Step::Create => order.push(w.create_profile("New")),
        Step::Edit => {
            let theme = ProfileTheme::starting(ProfileColor::Green.spec().swatch);
            w.act(Action::UpdateProfile {
                profile: first.clone(),
                patch: ProfilePatch {
                    name: Some(" Work ".into()),
                    icon: Some(Some("⭐".into())),
                    theme: Some(Some(theme.clone().into())),
                    ..Default::default()
                },
            });
            let edited = &w.state.profiles[&first];
            assert_eq!(edited.name, "Work");
            assert_eq!(edited.icon.as_deref(), Some("⭐"));
            assert_eq!(edited.theme.as_deref(), Some(&theme));
        }
        Step::Move => {
            w.act(Action::ReorderProfiles {
                order: vec![last.clone(), ProfileId::new("missing"), last],
            });
            order.rotate_right(1);
        }
        Step::Default => {
            w.set_setting("defaultProfileId", last.as_str());
            default = last;
        }
        Step::Switch(i) => {
            let window = before.window_order[i].clone();
            let to = if before.windows[&window].profile_id == first {
                last
            } else {
                first
            };
            w.act(Action::SwitchProfile {
                window: window.clone(),
                profile: to.clone(),
            });
            assert_eq!(w.state.windows[&window].profile_id, to);
        }
        Step::Delete => {
            let result = w.try_act(Action::DeleteProfile {
                profile: first.clone(),
            });
            if order.len() == 1 {
                assert!(result.is_err());
            } else {
                result.unwrap();
                order.remove(0);
                if first == default {
                    default = order[0].clone();
                }
                for (id, cleared) in before.cleared.iter() {
                    if cleared.profile_id != first {
                        assert_eq!(w.state.cleared.get(id), Some(cleared));
                    }
                }
                for win in before.windows.values() {
                    if win.profile_id == first
                        && win
                            .tab_ids
                            .iter()
                            .all(|id| before.tabs[id].profile_id == first)
                    {
                        assert_eq!(w.state.windows[&win.id].profile_id, default);
                    }
                }
            }
        }
        Step::Undo => {
            let window = before.window_order[0].clone();
            if state::closed::can_undo_clear(&before, &window) {
                w.act(Action::UndoClear {
                    window: window.clone(),
                });
                assert!(!w.state.cleared.contains_key(&window));
            }
        }
        Step::Reload => {
            w.state = reloaded(&before, w.now);
            for id in &order {
                let (a, b) = (&before.profiles[id], &w.state.profiles[id]);
                assert_eq!((&a.name, &a.icon, &a.theme), (&b.name, &b.icon, &b.theme));
            }
        }
    }
    let s = &w.state;
    assert_eq!(*s.profile_order, order);
    assert_eq!(s.settings.default_profile_id, default.as_str());
    assert!(
        s.cleared
            .values()
            .all(|c| s.profiles.contains_key(&c.profile_id))
    );
    for (i, id) in before.window_order.iter().enumerate() {
        let win = &s.windows[id];
        let old = &before.windows[id];
        if !matches!(op, Step::Switch(j) if i == j)
            && !(matches!(op, Step::Undo) && i == 0)
            && s.profiles.contains_key(&old.profile_id)
        {
            assert_eq!(win.profile_id, old.profile_id);
            assert_eq!(win.active_tab(), old.active_tab());
        }
        assert!(
            win.profiles_left_at
                .keys()
                .all(|p| s.profiles.contains_key(p))
        );
    }
    check_invariants(s);
}

fn walk(state: &BrowserState, now: state::model::Millis, depth: usize) {
    if depth == 0 {
        return;
    }
    for op in [
        Step::Create,
        Step::Edit,
        Step::Move,
        Step::Default,
        Step::Switch(0),
        Step::Switch(1),
        Step::Delete,
        Step::Undo,
        Step::Reload,
    ] {
        let mut w = World {
            state: state.clone(),
            now,
            ids: IdGen::with_launch(format!("walk{depth}")),
        };
        step(&mut w, op);
        walk(&w.state, w.now, depth - 1);
    }
}

#[test]
fn profile_lifecycle_in_two_windows() {
    let mut w = World::new();
    let window = w.open();
    w.open_tab(&window, "https://one.test/");
    w.open_tab(&window, "https://two.test/");
    w.act(Action::ClearUnpinned {
        window: window.clone(),
    });
    assert!(state::closed::can_undo_clear(&w.state, &window));
    w.open();
    w.create_profile("Other");
    walk(&w.state, w.now, 4);
}
