use crate::common;
use crate::common::{World, check_invariants};
use ardia_state::actions::Action;

fn named(w: &World, name: &str) -> ardia_state::GroupId {
    w.state
        .groups
        .values()
        .find(|g| g.name == name)
        .map(|g| g.id.clone())
        .expect("the group")
}

fn group(w: &mut World, tabs: &[&ardia_state::TabId], name: &str) -> ardia_state::GroupId {
    w.act(Action::GroupTabs {
        tabs: tabs.iter().map(|t| (*t).clone()).collect(),
        name: name.into(),
        pinned: false,
    });
    named(w, name)
}

#[test]
fn grouping_a_child_groups_tab_with_its_parents_tab_nests_in_the_parent() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "a.com");
    let b = w.open_tab(&win, "b.com");
    let c = w.open_tab(&win, "c.com");
    let outer = group(&mut w, &[&a, &b, &c], "Outer");
    let inner = group(&mut w, &[&a], "Inner");
    assert_eq!(w.state.groups[&inner].parent_id.as_ref(), Some(&outer));
    let made = group(&mut w, &[&a, &c], "Made");
    let g = &w.state.groups[&made];
    assert_eq!(
        g.parent_id.as_ref(),
        Some(&outer),
        "the shared parent holds it"
    );
    assert_eq!(w.state.groups[&outer].tab_ids.len(), 3);
    assert!(w.state.groups[&outer].tab_ids.contains(&b));
    assert!(
        !w.state.groups.contains_key(&inner),
        "the emptied child closes"
    );
    check_invariants(&w.state);
}

#[test]
fn grouping_across_a_sibling_child_takes_the_tab_out_of_that_child() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "a.com");
    let b = w.open_tab(&win, "b.com");
    let c = w.open_tab(&win, "c.com");
    let outer = group(&mut w, &[&a, &b, &c], "Outer");
    let inner = group(&mut w, &[&a, &b], "Inner");
    let made = group(&mut w, &[&b, &c], "Made");
    assert_eq!(
        w.state.groups[&made].parent_id.as_ref(),
        Some(&outer),
        "nests in the deepest group holding both"
    );
    assert_eq!(w.state.groups[&made].tab_ids, vec![b.clone(), c.clone()]);
    assert_eq!(w.state.groups[&inner].tab_ids, vec![a.clone()]);
    assert_eq!(w.state.groups[&outer].tab_ids, vec![a, b, c]);
    check_invariants(&w.state);
}

#[test]
fn grouping_inside_a_pinned_group_nests_and_stays_pinned() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "a.com");
    let b = w.open_tab(&win, "b.com");
    w.act(Action::GroupTabs {
        tabs: vec![a.clone(), b.clone()],
        name: "Outer".into(),
        pinned: true,
    });
    let outer = named(&w, "Outer");
    let inner = group(&mut w, &[&a], "Inner");
    let made = group(&mut w, &[&a, &b], "Made");
    let g = &w.state.groups[&made];
    assert_eq!(g.parent_id.as_ref(), Some(&outer));
    assert!(g.pinned, "a nested group takes its parent's pin");
    assert!(!w.state.groups.contains_key(&inner));
    check_invariants(&w.state);
}

#[test]
fn a_link_opened_from_a_nested_groups_tab_sits_next_to_its_opener() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "a.com");
    let b = w.open_tab(&win, "b.com");
    let c = w.open_tab(&win, "c.com");
    let outer = group(&mut w, &[&a, &b, &c], "Outer");
    let inner = group(&mut w, &[&a, &b], "Inner");
    let child = w
        .act(Action::NewTab {
            window: win.clone(),
            tab: ardia_state::actions::NewTab {
                url: Some("d.com".into()),
                opener: Some(a.clone()),
                ..Default::default()
            },
        })
        .tab
        .expect("a tab");
    let order = w.order(&win);
    let at = |t: &ardia_state::TabId| order.iter().position(|id| id == t).unwrap();
    assert_eq!(at(&child), at(&a) + 1, "right after its opener");
    assert_eq!(
        w.state.groups[&inner].tab_ids,
        vec![a.clone(), child.clone(), b.clone()]
    );
    assert_eq!(w.state.groups[&outer].tab_ids, vec![a, child, b, c]);
    check_invariants(&w.state);
}

#[test]
fn grouping_a_tab_inside_a_collapsed_group_keeps_it_tucked_away() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "a.com");
    let outer = group(&mut w, &[&a], "Outer");
    let b = w.open_tab(&win, "b.com");
    w.act(Action::UpdateGroup {
        group: outer.clone(),
        patch: ardia_state::GroupPatch {
            collapsed: Some(true),
            ..Default::default()
        },
    });
    assert_eq!(w.active(&win), b);
    let inner = group(&mut w, &[&a], "Inner");
    assert_eq!(w.state.groups[&inner].parent_id.as_ref(), Some(&outer));
    assert_eq!(
        w.state.groups[&outer].shown_tab_ids, None,
        "a new child group doesn't open a row under its collapsed parent"
    );
    check_invariants(&w.state);
}

fn chained_session(depth: usize) -> (serde_json::Map<String, serde_json::Value>, Vec<String>) {
    let mut w = World::new();
    let win = w.open();
    let tab = w.open_tab(&win, "deep.test");
    let other = w.open_tab(&win, "other.test");
    let first = group(&mut w, &[&tab], "Level 0");
    let mut doc = match w.state.to_session_value() {
        serde_json::Value::Object(doc) => doc,
        other => panic!("session is not an object: {other}"),
    };
    let groups = doc
        .get_mut("groups")
        .and_then(serde_json::Value::as_array_mut)
        .expect("saved groups");
    let template = groups[0].clone();
    groups.clear();
    let mut ids = Vec::with_capacity(depth);
    for level in 0..depth {
        let mut g = template.clone();
        let id = if level == 0 {
            first.to_string()
        } else {
            format!("chain-{level}")
        };
        g["id"] = serde_json::json!(id);
        g["name"] = serde_json::json!(format!("Level {level}"));
        g["parentId"] = match ids.last() {
            Some(parent) => serde_json::json!(parent),
            None => serde_json::Value::Null,
        };
        let members: Vec<&str> = if level == depth - 1 {
            vec![tab.as_str(), other.as_str()]
        } else {
            vec![tab.as_str()]
        };
        g["tabIds"] = serde_json::json!(members);
        groups.push(g);
        ids.push(id);
    }
    (doc, ids)
}

#[test]
fn a_ten_thousand_deep_chain_restores_quickly_within_the_nesting_limit() {
    let (doc, ids) = chained_session(10_000);
    let started = std::time::Instant::now();
    let (data, _) = ardia_state::persistence::session::session_from_doc(
        doc,
        ardia_state::persistence::session::LoadOptions::default(),
    );
    let (state, repaired) = ardia_state::BrowserState::hydrate(data, common::T0);
    let took = started.elapsed();
    assert!(took.as_secs_f64() < 5.0, "restoring took {took:?}");
    let limit = ardia_state::groups::MAX_GROUP_DEPTH;
    assert_eq!(state.groups.len(), limit + 1);
    for id in &ids[..=limit] {
        assert!(state.groups.contains_key(id.as_str()), "{id} was kept");
    }
    let deepest = &state.groups[ids[limit].as_str()];
    assert_eq!(
        ardia_state::groups::depth(&state.groups, deepest.id.as_str()),
        limit
    );
    assert_eq!(
        deepest.tab_ids.len(),
        2,
        "the deeper groups' tabs stay grouped"
    );
    assert!(repaired >= 10_000 - limit - 1);
    check_invariants(&state);
    let mut w = World::from_state(state);
    let win = w.state.window_order[0].clone();
    let started = std::time::Instant::now();
    let fresh = w.open_tab(&win, "fresh.test");
    w.act(Action::Navigate {
        tab: fresh,
        input: "https://fresh.test/next".into(),
    });
    assert!(started.elapsed().as_secs_f64() < 2.0);
}

#[test]
fn a_reopened_tab_takes_its_old_place_in_a_nested_group_and_its_parents() {
    for closed in 1..=2 {
        let mut w = World::new();
        let win = w.open();
        let a = w.open_tab(&win, "a.com");
        let b = w.open_tab(&win, "b.com");
        let c = w.open_tab(&win, "c.com");
        let d = w.open_tab(&win, "d.com");
        let e = w.open_tab(&win, "e.com");
        let members = [a.clone(), b.clone(), c.clone(), d.clone()];
        let outer = group(&mut w, &[&a, &b, &c, &d], "Outer");
        let inner = group(&mut w, &[&b, &c], "Inner");
        let before = w.order(&win);
        w.close(&[&members[closed]]);
        w.act(Action::ReopenClosed {
            window: Some(win.clone()),
        });
        let back = w.active(&win);
        let swap = |ids: &[ardia_state::TabId]| {
            ids.iter()
                .map(|id| {
                    if *id == members[closed] {
                        back.clone()
                    } else {
                        id.clone()
                    }
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            w.state.groups[&inner].tab_ids,
            swap(&[b.clone(), c.clone()]),
            "inner order after reopening member {closed}"
        );
        assert_eq!(
            w.state.groups[&outer].tab_ids,
            swap(&members),
            "outer order after reopening member {closed}"
        );
        assert_eq!(
            w.order(&win),
            swap(&before),
            "window order after reopening member {closed}"
        );
        assert_eq!(w.order(&win).last(), Some(&e));
        check_invariants(&w.state);
    }
}

#[test]
fn a_group_never_nests_past_the_limit() {
    let mut w = World::new();
    let win = w.open();
    let tabs: Vec<ardia_state::TabId> = (0..=ardia_state::groups::MAX_GROUP_DEPTH + 1)
        .map(|i| w.open_tab(&win, &format!("t{i}.test")))
        .collect();
    let mut chain = Vec::new();
    for level in 0..=ardia_state::groups::MAX_GROUP_DEPTH {
        let members: Vec<&ardia_state::TabId> = tabs[level..].iter().collect();
        chain.push(group(&mut w, &members, &format!("Level {level}")));
    }
    let deepest = chain.last().unwrap().clone();
    assert_eq!(
        ardia_state::groups::depth(&w.state.groups, deepest.as_str()),
        ardia_state::groups::MAX_GROUP_DEPTH
    );
    let loose = w.open_tab(&win, "loose.test");
    let side = group(&mut w, &[&loose], "Side");
    let refused = w.try_act(Action::MoveGroup {
        group: side.clone(),
        before: None,
        pinned: false,
        parent: Some(deepest.clone()),
    });
    assert!(
        refused.is_err(),
        "nesting under the deepest group is refused"
    );
    assert_eq!(w.state.groups[&side].parent_id, None);
    w.act(Action::GroupTabs {
        tabs: vec![tabs.last().unwrap().clone()],
        name: "Too deep".into(),
        pinned: false,
    });
    assert!(
        w.state.groups.values().all(|g| g.name != "Too deep"),
        "a group past the limit folds into the deepest one"
    );
    assert!(
        w.state.groups[&deepest]
            .tab_ids
            .contains(tabs.last().unwrap())
    );
    assert!(
        w.state
            .groups
            .keys()
            .all(|g| ardia_state::groups::depth(&w.state.groups, g.as_str())
                <= ardia_state::groups::MAX_GROUP_DEPTH)
    );
    check_invariants(&w.state);
}

#[test]
fn a_restored_group_lists_its_members_in_the_windows_tab_order() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "a.test");
    let b = w.open_tab(&win, "b.test");
    let id = group(&mut w, &[&a, &b], "Pair");
    let mut doc = w.state.to_session_value();
    let saved = doc["groups"]
        .as_array_mut()
        .expect("saved groups")
        .iter_mut()
        .find(|g| g["id"] == serde_json::json!(id.as_str()))
        .expect("the group");
    saved["tabIds"] = serde_json::json!([b.as_str(), a.as_str()]);
    let serde_json::Value::Object(doc) = doc else {
        panic!("session is not an object");
    };
    let (data, _) = ardia_state::persistence::session::session_from_doc(
        doc,
        ardia_state::persistence::session::LoadOptions::default(),
    );
    let state = ardia_state::BrowserState::from_session(data, common::T0);
    assert_eq!(state.groups[&id].tab_ids, vec![a, b]);
    check_invariants(&state);
}

#[test]
fn chromium_group_tokens_survive_closing_and_reopening_a_group_or_window() {
    for close_window in [false, true] {
        let mut w = World::new();
        let other = w.open();
        let win = w.open();
        let a = w.open_tab(&win, "a.test");
        let b = w.open_tab(&win, "b.test");
        let outer = group(&mut w, &[&a, &b], "Outer");
        let inner = group(&mut w, &[&a], "Inner");
        for (id, token) in [(&outer, "first"), (&inner, "second")] {
            w.act(Action::UpdateGroup {
                group: id.clone(),
                patch: ardia_state::GroupPatch {
                    chromium_group_id: Some(token.into()),
                    ..Default::default()
                },
            });
        }
        if close_window {
            w.act(Action::CloseWindow { window: win });
        } else {
            w.act(Action::CloseGroup { group: outer });
        }
        w.state = common::reloaded(&w.state, w.now);
        w.act(Action::ReopenClosed {
            window: Some(other),
        });
        for (name, token) in [("Outer", "first"), ("Inner", "second")] {
            assert_eq!(
                w.state.groups[&named(&w, name)].chromium_group_id(),
                Some(token)
            );
        }
        check_invariants(&w.state);
    }
}

#[test]
fn reopening_an_older_copy_keeps_the_live_chromium_group_as_import_target() {
    for close_window in [false, true] {
        let mut w = World::new();
        let other = w.open();
        let win = w.open();
        let imported = |w: &mut World, window: &ardia_state::WindowId, name: &str| {
            let tab = w.open_tab(window, "a.test");
            let id = group(w, &[&tab], name);
            w.act(Action::UpdateGroup {
                group: id.clone(),
                patch: ardia_state::GroupPatch {
                    chromium_group_id: Some("source".into()),
                    ..Default::default()
                },
            });
            id
        };
        let original = imported(&mut w, &win, "Original");
        if close_window {
            w.act(Action::CloseWindow { window: win });
        } else {
            w.act(Action::CloseGroup { group: original });
        }
        let live = imported(&mut w, &other, "Live");
        w.act(Action::ReopenClosed {
            window: Some(other),
        });
        assert_eq!(w.state.groups[&live].chromium_group_id(), Some("source"));
        let restored = &w.state.groups[&named(&w, "Original")];
        assert_eq!(restored.tab_ids.len(), 1);
        assert_eq!(restored.chromium_group_id(), None);
        check_invariants(&w.state);
    }
}

struct Nest {
    window: ardia_state::WindowId,
    tabs: [ardia_state::TabId; 3],
    trip: ardia_state::GroupId,
    hotels: ardia_state::GroupId,
}

fn trip_with_hotels(w: &mut World, kind: ardia_state::windows::WindowKind) -> Nest {
    let window = w
        .act(Action::OpenWindow {
            kind,
            profile: None,
            url: Some("https://start.test/".into()),
            frame: None,
        })
        .window
        .expect("a window");
    let a = w.open_tab(&window, "a.com");
    let b = w.open_tab(&window, "b.com");
    let c = w.open_tab(&window, "c.com");
    let trip = group(w, &[&a, &b, &c], "Trip");
    let hotels = group(w, &[&b, &c], "Hotels");
    assert_eq!(w.state.groups[&hotels].parent_id.as_ref(), Some(&trip));

    Nest {
        window,
        tabs: [a, b, c],
        trip,
        hotels,
    }
}

fn reopen_into_the_nest(w: &mut World, nest: &Nest, closed: usize) {
    for _ in 0..closed {
        w.act(Action::ReopenClosed {
            window: Some(nest.window.clone()),
        });
        check_invariants(&w.state);

        if let Some(hotels) = w.state.groups.get(&nest.hotels) {
            assert_eq!(hotels.parent_id.as_ref(), Some(&nest.trip));
        }
    }

    let trip = &w.state.groups[&nest.trip];
    let hotels = &w.state.groups[&nest.hotels];
    assert_eq!(w.state.groups.len(), 2);
    assert_eq!((trip.name.as_str(), trip.tab_ids.len()), ("Trip", 3));
    assert_eq!((hotels.name.as_str(), hotels.tab_ids.len()), ("Hotels", 2));
}

#[test]
fn a_reopened_tab_brings_its_group_back_inside_the_open_parent() {
    let mut w = World::new();
    let nest = trip_with_hotels(&mut w, ardia_state::windows::WindowKind::Main);
    let before = w.urls(&nest.window);
    w.close(&[&nest.tabs[1]]);
    w.close(&[&nest.tabs[2]]);
    assert!(!w.state.groups.contains_key(&nest.hotels));

    reopen_into_the_nest(&mut w, &nest, 2);
    assert_eq!(w.urls(&nest.window), before);
}

#[test]
fn reopening_every_tab_of_a_closed_nest_brings_the_whole_nest_back() {
    let mut w = World::new();
    let nest = trip_with_hotels(&mut w, ardia_state::windows::WindowKind::Main);
    let before = w.urls(&nest.window);
    for tab in &nest.tabs {
        w.close(&[tab]);
    }
    assert!(w.state.groups.is_empty());

    reopen_into_the_nest(&mut w, &nest, 3);
    assert_eq!(w.urls(&nest.window), before);
}

#[test]
fn reopening_a_private_windows_closed_group_brings_the_whole_nest_back() {
    let mut w = World::new();
    let nest = trip_with_hotels(&mut w, ardia_state::windows::WindowKind::Incognito);
    let before = w.urls(&nest.window);
    w.act(Action::CloseGroup {
        group: nest.trip.clone(),
    });
    assert!(w.state.groups.is_empty());

    reopen_into_the_nest(&mut w, &nest, 3);
    assert_eq!(w.urls(&nest.window), before);
}

#[test]
fn a_tab_reopened_from_a_dissolved_group_returns_to_the_open_parent() {
    let mut w = World::new();
    let nest = trip_with_hotels(&mut w, ardia_state::windows::WindowKind::Main);
    let before = w.urls(&nest.window);
    w.act(Action::UpdateGroup {
        group: nest.hotels.clone(),
        patch: ardia_state::GroupPatch {
            auto_ungroup: Some(true),
            ..Default::default()
        },
    });
    w.close(&[&nest.tabs[2]]);
    assert!(!w.state.groups.contains_key(&nest.hotels));

    w.act(Action::ReopenClosed {
        window: Some(nest.window.clone()),
    });
    check_invariants(&w.state);
    assert_eq!(w.state.groups.len(), 1);
    assert_eq!(w.state.groups[&nest.trip].tab_ids.len(), 3);
    assert_eq!(w.urls(&nest.window), before);
}

#[test]
fn a_group_reopened_inside_a_pinned_parent_takes_the_parents_pin() {
    let mut w = World::new();
    let nest = trip_with_hotels(&mut w, ardia_state::windows::WindowKind::Main);
    w.close(&[&nest.tabs[1]]);
    w.close(&[&nest.tabs[2]]);
    w.act(Action::UpdateGroup {
        group: nest.trip.clone(),
        patch: ardia_state::GroupPatch {
            pinned: Some(true),
            ..Default::default()
        },
    });
    assert!(w.state.groups[&nest.trip].pinned);

    reopen_into_the_nest(&mut w, &nest, 2);
    assert!(w.state.groups[&nest.hotels].pinned);

    for tab in &w.state.groups[&nest.hotels].tab_ids {
        let tab = &w.state.tabs[tab];
        assert_eq!(tab.pinned_url.as_deref(), Some(tab.url.as_str()));
    }
}

#[test]
fn reopening_tabs_does_not_copy_a_parent_that_moved_to_another_window() {
    let mut w = World::new();
    let here = w.open();
    let there = w.open();
    let a = w.open_tab(&here, "a.com");
    let b = w.open_tab(&here, "b.com");
    let c = w.open_tab(&here, "c.com");
    let trip = group(&mut w, &[&a, &b, &c], "Trip");
    group(&mut w, &[&b], "Hotels");
    group(&mut w, &[&c], "Flights");
    w.close(&[&b]);
    w.close(&[&c]);
    w.act(Action::MoveGroupToWindow {
        group: trip.clone(),
        window: there.clone(),
    });

    for _ in 0..2 {
        w.act(Action::ReopenClosed {
            window: Some(here.clone()),
        });
        check_invariants(&w.state);
    }

    assert_eq!(w.state.groups.len(), 3);
    assert_eq!(w.state.groups[&trip].window_id, there);
    for name in ["Hotels", "Flights"] {
        let group = &w.state.groups[&named(&w, name)];
        assert_eq!((&group.window_id, &group.parent_id), (&here, &None));
    }
}

#[derive(Clone, Copy, Debug)]
enum Moved {
    Nowhere,
    ToAnotherWindow,
    ToAnotherProfile,
}

const LEVELS: [&str; 3] = ["Trip", "Hotels", "Rooms"];

fn holders_of(w: &World, tab: &ardia_state::TabId) -> Vec<ardia_state::GroupId> {
    let mut holders: Vec<_> = w
        .state
        .groups
        .values()
        .filter(|g| g.tab_ids.contains(tab))
        .map(|g| g.id.clone())
        .collect();
    holders.sort_by_key(|g| ardia_state::groups::depth(&w.state.groups, g.as_str()));
    holders
}

fn set_pinned(w: &mut World, group: &ardia_state::GroupId, pinned: bool) {
    w.act(Action::UpdateGroup {
        group: group.clone(),
        patch: ardia_state::GroupPatch {
            pinned: Some(pinned),
            ..Default::default()
        },
    });
}

fn reopen_a_nest(closed: usize, auto: usize, was_pinned: bool, pinned: bool, moved: Moved) {
    let case = format!("{closed} closed, auto {auto:03b}, {was_pinned} to {pinned}, {moved:?}");
    let mut w = World::new();
    let there = w.open();
    let here = w.open();
    let profile = w.default_profile();
    let other = w.create_profile("Other");
    let loose = w.open_tab(&here, "loose.test");
    let tabs: Vec<_> = (0..6)
        .map(|i| w.open_tab(&here, &format!("t{i}.test")))
        .collect();

    let ids: Vec<_> = LEVELS
        .iter()
        .enumerate()
        .map(|(level, name)| group(&mut w, &tabs[level * 2..].iter().collect::<Vec<_>>(), name))
        .collect();
    set_pinned(&mut w, &ids[0], was_pinned);
    for (level, id) in ids.iter().enumerate() {
        w.act(Action::UpdateGroup {
            group: id.clone(),
            patch: ardia_state::GroupPatch {
                auto_ungroup: Some(auto & (1 << level) != 0),
                ..Default::default()
            },
        });
    }

    w.act(Action::ActivateTab { tab: loose });
    let mut lineages = Vec::new();
    for tab in tabs.iter().rev().take(closed) {
        let url = w.state.tabs[tab].url.clone();
        let lineage = holders_of(&w, tab);
        w.close(&[tab]);
        if was_pinned {
            w.act(Action::RemoveClosedPin { tab: tab.clone() });
        }
        check_invariants(&w.state);
        assert!(!w.state.tabs.contains_key(tab), "{case}: {url} closed");

        let entry = w
            .state
            .closed
            .tabs
            .iter()
            .find(|c| c.tab.url == url && !c.pinned_tile)
            .map(|c| c.id.clone())
            .expect("a closed entry");
        lineages.push((url, entry, lineage));
    }

    if let Some(root) = ids.iter().find(|id| w.state.groups.contains_key(*id)) {
        set_pinned(&mut w, root, pinned);
    }
    if let Some(root) = ids.iter().find(|id| w.state.groups.contains_key(*id)) {
        match moved {
            Moved::Nowhere => {}
            Moved::ToAnotherWindow => {
                w.act(Action::MoveGroupToWindow {
                    group: root.clone(),
                    window: there.clone(),
                });
            }
            Moved::ToAnotherProfile => {
                w.act(Action::MoveGroupToProfile {
                    group: root.clone(),
                    profile: other,
                    background: true,
                    place: None,
                });
            }
        }
        check_invariants(&w.state);
    }
    let homes: Vec<_> = ids
        .iter()
        .map(|id| w.state.groups.get(id).map(|g| g.window_id.clone()))
        .collect();

    for (url, entry, lineage) in lineages.iter().rev() {
        let back = w
            .act(Action::RestoreClosed {
                id: entry.clone(),
                window: Some(here.clone()),
            })
            .tab
            .expect("a reopened tab");
        check_invariants(&w.state);
        assert_eq!(&w.state.tabs[&back].url, url, "{case}");

        let expected: Vec<_> = lineage
            .iter()
            .filter(|id| {
                let level = ids.iter().position(|i| i == *id).unwrap();
                let dissolves = auto & (1 << level) != 0 && !was_pinned;
                match &homes[level] {
                    Some(home) if *home == here => true,
                    Some(_) => !dissolves && lineage.last() == Some(id),
                    None => !dissolves,
                }
            })
            .map(|id| LEVELS[ids.iter().position(|i| i == id).unwrap()])
            .collect();
        let holders = holders_of(&w, &back);
        let names: Vec<_> = holders
            .iter()
            .map(|id| w.state.groups[id].name.as_str())
            .collect();
        assert_eq!(names, expected, "{case}: groups around {url}");

        let joins_open = ids
            .iter()
            .zip(&homes)
            .any(|(id, home)| lineage.contains(id) && home.as_ref() == Some(&here));
        let pin = if joins_open { pinned } else { was_pinned };
        for id in &holders {
            let group = &w.state.groups[id];
            assert_eq!(group.pinned, pin, "{case}: pin of {}", group.name);
        }

        for (name, home) in LEVELS.iter().zip(&homes) {
            if home.as_ref().is_some_and(|home| *home != here) {
                continue;
            }
            let copies = w
                .state
                .groups
                .values()
                .filter(|g| g.name == *name && g.window_id == here && g.profile_id == profile)
                .count();
            assert!(copies <= 1, "{case}: {copies} copies of {name}");
        }
    }
}

#[test]
fn reopened_tabs_find_their_groups_in_every_state_of_a_nest() {
    for closed in 1..=6 {
        for auto in 0..1 << LEVELS.len() {
            for (was_pinned, pinned) in [(false, false), (false, true), (true, false), (true, true)]
            {
                for moved in [
                    Moved::Nowhere,
                    Moved::ToAnotherWindow,
                    Moved::ToAnotherProfile,
                ] {
                    reopen_a_nest(closed, auto, was_pinned, pinned, moved);
                }
            }
        }
    }
}

#[test]
fn a_group_reopened_past_the_nesting_limit_folds_into_its_parent() {
    let limit = ardia_state::groups::MAX_GROUP_DEPTH;
    let mut w = World::new();
    let win = w.open();
    let loose = w.open_tab(&win, "loose.test");
    let tabs: Vec<_> = (0..=limit)
        .map(|i| w.open_tab(&win, &format!("t{i}.test")))
        .collect();
    let chain: Vec<_> = (0..=limit)
        .map(|level| {
            let members: Vec<_> = tabs[level..].iter().collect();
            group(&mut w, &members, &format!("Level {level}"))
        })
        .collect();
    let side = group(&mut w, &[&loose], "Side");
    w.close(&[&tabs[limit]]);
    assert!(!w.state.groups.contains_key(&chain[limit]));
    w.act(Action::MoveGroup {
        group: chain[0].clone(),
        before: None,
        pinned: false,
        parent: Some(side.clone()),
    });

    let back = w
        .act(Action::ReopenClosed { window: Some(win) })
        .tab
        .expect("a reopened tab");
    check_invariants(&w.state);

    let mut expected = vec![side];
    expected.extend_from_slice(&chain[..limit]);
    assert_eq!(holders_of(&w, &back), expected);
}
