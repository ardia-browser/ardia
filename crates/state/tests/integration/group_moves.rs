use crate::common::{World, check_invariants};
use state::actions::{Action, can_move_group};

fn group_of(w: &World, name: &str) -> state::GroupId {
    w.state
        .groups
        .values()
        .find(|g| g.name == name)
        .map(|g| g.id.clone())
        .expect("the group")
}

#[test]
fn a_dragged_group_moves_as_one_block_before_a_tab() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "a.com");
    let b = w.open_tab(&win, "b.com");
    let c = w.open_tab(&win, "c.com");
    let d = w.open_tab(&win, "d.com");
    w.act(Action::CreateGroup {
        tabs: vec![c.clone(), d.clone()],
        name: "Late".into(),
    });
    let late = group_of(&w, "Late");
    w.act(Action::MoveGroup {
        group: late.clone(),
        before: Some(a.clone()),
        pinned: false,
        parent: None,
    });
    let order = w.order(&win);
    let at = |t| order.iter().position(|id| id == t).unwrap();
    assert_eq!(at(&d), at(&c) + 1);
    assert_eq!(at(&a), at(&d) + 1);
    assert!(at(&b) > at(&a));
    assert_eq!(w.state.groups[&late].tab_ids, vec![c, d]);
    check_invariants(&w.state);
}

#[test]
fn a_group_dropped_into_another_nests_and_pins_with_it() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "a.com");
    let b = w.open_tab(&win, "b.com");
    let c = w.open_tab(&win, "c.com");
    w.act(Action::CreateGroup {
        tabs: vec![a],
        name: "Outer".into(),
    });
    w.act(Action::CreateGroup {
        tabs: vec![b.clone(), c],
        name: "Inner".into(),
    });
    let outer = group_of(&w, "Outer");
    let inner = group_of(&w, "Inner");
    w.act(Action::UpdateGroup {
        group: outer.clone(),
        patch: state::GroupPatch {
            pinned: Some(true),
            ..Default::default()
        },
    });
    w.act(Action::MoveGroup {
        group: inner.clone(),
        before: None,
        pinned: false,
        parent: Some(outer.clone()),
    });
    let g = &w.state.groups[&inner];
    assert_eq!(g.parent_id.as_ref(), Some(&outer));
    assert!(g.pinned, "a nested group takes its parent's pin");
    assert!(w.state.groups[&outer].tab_ids.contains(&b));
    assert!(
        !can_move_group(&w.state.groups, &outer, None, Some(&inner)),
        "no loops"
    );
    assert!(
        w.try_act(Action::MoveGroup {
            group: inner.clone(),
            before: Some(b),
            pinned: false,
            parent: None
        })
        .is_err()
    );
    check_invariants(&w.state);
}

#[test]
fn a_nested_group_can_leave_its_only_child_parent() {
    let mut w = World::new();
    let win = w.open();
    let inner_tab = w.open_tab(&win, "inner.com");
    w.act(Action::GroupTabs {
        tabs: vec![inner_tab.clone()],
        name: "Outer".into(),
        pinned: false,
    });
    w.act(Action::GroupTabs {
        tabs: vec![inner_tab.clone()],
        name: "Inner".into(),
        pinned: false,
    });
    let outer = group_of(&w, "Outer");
    let inner = group_of(&w, "Inner");
    w.act(Action::MoveGroup {
        group: inner.clone(),
        before: None,
        pinned: false,
        parent: None,
    });
    assert!(!w.state.groups.contains_key(&outer));
    assert_eq!(w.state.groups[&inner].parent_id, None);
    assert_eq!(w.state.groups[&inner].tab_ids, vec![inner_tab]);
    check_invariants(&w.state);
}

#[test]
fn a_batched_tab_placed_after_a_tab_dropped_into_a_folder_stays_out_of_the_folder() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "a.test");
    let b = w.open_tab(&win, "b.test");
    w.act(Action::CreateGroup {
        tabs: vec![a.clone(), b.clone()],
        name: "Folder".into(),
    });
    let group = w.state.group_of(a.as_str()).expect("a folder").id.clone();
    let at = w
        .order(&win)
        .iter()
        .position(|t| *t == a)
        .expect("a is listed");
    let store = state::store::BrowserStore::in_memory(
        w.state.clone(),
        state::ids::IdGen::with_launch("batch"),
    );
    let mut placed = Vec::new();
    store
        .dispatch_batch_with(|tx| {
            let x = tx
                .run_batch_action(Action::NewTab {
                    window: win.clone(),
                    tab: state::NewTab {
                        url: Some("x.test".into()),
                        background: true,
                        index: Some(at),
                        group: Some(group.clone()),
                        ..state::NewTab::default()
                    },
                })?
                .tab
                .clone()
                .expect("x opened");
            let y = tx
                .run_batch_action(Action::NewTab {
                    window: win.clone(),
                    tab: state::NewTab {
                        url: Some("y.test".into()),
                        background: true,
                        after: Some(x.clone()),
                        ..state::NewTab::default()
                    },
                })?
                .tab
                .clone()
                .expect("y opened");
            placed = vec![x, y];
            Ok(())
        })
        .expect("the batch applies");
    let state = store.snapshot();
    let [x, y] = [placed[0].clone(), placed[1].clone()];
    let order: Vec<_> = state.windows[&win]
        .tab_ids
        .iter()
        .filter(|t| [&x, &a, &b, &y].contains(t))
        .cloned()
        .collect();
    assert_eq!(order, [x, a, b, y.clone()], "the folder stays in one piece");
    assert!(
        state.group_of(y.as_str()).is_none(),
        "y never joined the folder"
    );
    check_invariants(&state);
}

#[test]
fn a_tab_dropped_on_an_ancestor_leaves_every_folder_below_it() {
    for pinned in [false, true] {
        for depth in [1, 2, 3, state::groups::MAX_GROUP_DEPTH] {
            let mut w = World::new();
            let win = w.open();
            let tab = w.open_tab(&win, "https://docs.example/");
            let mut chain = Vec::new();
            for i in 0..=depth {
                let made = w.act(Action::GroupTabs {
                    tabs: vec![tab.clone()],
                    name: format!("Folder {i}"),
                    pinned,
                });
                chain.push(made.group.unwrap());
            }
            for (level, target) in chain.iter().enumerate().take(depth) {
                let mut moved = World::from_state(w.state.clone());
                if pinned {
                    moved.act(Action::MoveIntoFolder {
                        tab: tab.clone(),
                        group: target.clone(),
                        before: None,
                    });
                } else {
                    moved.act(Action::RemoveFromGroups {
                        tabs: vec![tab.clone()],
                    });
                    moved.act(Action::DropIntoGroup {
                        group: target.clone(),
                        tabs: vec![tab.clone()],
                    });
                }
                for s in [
                    &moved.state,
                    &crate::common::reloaded(&moved.state, moved.now),
                ] {
                    assert_eq!(s.groups.len(), level + 1, "depth {depth}, target {level}");
                    assert_eq!(&s.group_of(tab.as_str()).unwrap().id, target);
                    check_invariants(s);
                }
            }
        }
    }
}

#[test]
fn folder_edits_survive_moves_and_reloads_in_every_order() {
    use state::GroupPatch;
    use state::groups::GroupColor;

    let mut seed = World::new();
    let win = seed.open();
    let docs = seed.open_tab(&win, "https://docs.example/");
    let news = seed.open_tab(&win, "https://news.example/");
    let mail = seed.open_tab(&win, "https://mail.example/");
    let mut make = |tabs, name: &str| {
        seed.act(Action::GroupTabs {
            tabs,
            name: name.into(),
            pinned: true,
        })
        .group
        .unwrap()
    };
    let outer = make(vec![mail.clone()], "Work");
    let middle = make(vec![news.clone(), docs.clone()], "Team");
    let inner = make(vec![docs.clone()], "Draft");
    for trace in 0..6usize.pow(4) {
        let mut w = World::from_state(seed.state.clone());
        let mut nested = false;
        let mut moved = false;
        let mut edited = false;
        let mut collapsed = false;
        let mut steps = trace;
        for _ in 0..4 {
            let step = steps % 6;
            steps /= 6;
            match step {
                0 => {
                    nested = !nested;
                    w.act(Action::MoveGroup {
                        group: middle.clone(),
                        parent: nested.then(|| outer.clone()),
                        pinned: true,
                        before: None,
                    });
                }
                1 if !moved => {
                    moved = true;
                    w.act(Action::MoveIntoFolder {
                        tab: docs.clone(),
                        group: outer.clone(),
                        before: Some(mail.clone()),
                    });
                }
                2 => {
                    edited = true;
                    w.act(Action::RenameTab {
                        tab: docs.clone(),
                        title: Some("My notes".into()),
                    });
                    w.act(Action::UpdateGroup {
                        group: middle.clone(),
                        patch: GroupPatch {
                            name: Some("  Research  ".into()),
                            color: Some(Some(GroupColor::Cyan)),
                            icon: Some(Some("🔬".into())),
                            ..Default::default()
                        },
                    });
                }
                3 | 4 => {
                    collapsed = step == 3;
                    w.act(Action::UpdateGroup {
                        group: middle.clone(),
                        patch: GroupPatch {
                            collapsed: Some(collapsed),
                            ..Default::default()
                        },
                    });
                }
                5 => w.state = crate::common::reloaded(&w.state, w.now),
                _ => continue,
            }
            let s = &w.state;
            let team = &s.groups[&middle];
            assert_eq!(team.parent_id.as_ref(), nested.then_some(&outer));
            assert_eq!(team.collapsed, collapsed);
            assert_eq!(team.name, if edited { "Research" } else { "Team" });
            assert_eq!(team.icon.as_deref(), edited.then_some("🔬"));
            assert_eq!(team.color, edited.then_some(GroupColor::Cyan));
            assert_eq!(
                s.tabs[&docs].custom_title.as_deref(),
                edited.then_some("My notes")
            );
            assert_eq!(s.groups.contains_key(&inner), !moved);
            assert_eq!(s.group_of(news.as_str()).unwrap().id, middle);
            assert_eq!(
                &s.group_of(docs.as_str()).unwrap().id,
                if moved { &outer } else { &inner },
                "trace {trace}"
            );
            check_invariants(s);
        }
    }
}
