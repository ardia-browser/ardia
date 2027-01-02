use crate::common::{World, check_invariants};
use state::actions::{Action, ProfileLane};
use state::model::TabPin;
use state::{GroupId, ProfileId, TabId, WindowId};

fn folder(w: &mut World, tabs: Vec<TabId>) -> GroupId {
    w.act(Action::GroupTabs {
        tabs,
        name: "Reading".into(),
        pinned: false,
    })
    .group
    .unwrap()
}

#[test]
fn reopened_tabs_stay_together_after_the_rest_of_the_folder_moves() {
    for mask in (1u32..15).filter(|m| m.count_ones() >= 2) {
        for newest in [false, true] {
            let mut w = World::new();
            let source = w.open();
            let target = w.open();
            w.open_tab(&source, "https://outside.test/");
            let members = ["a", "b", "c", "d"]
                .map(|name| w.open_tab(&source, &format!("https://{name}.test/")));
            let original = folder(&mut w, members.to_vec());
            let closed: Vec<_> = members
                .iter()
                .enumerate()
                .filter_map(|(i, t)| (mask & (1 << i) != 0).then_some(t))
                .collect();
            let pages: Vec<_> = closed
                .iter()
                .map(|id| w.state.tabs[*id].url.clone())
                .collect();
            w.close(&closed);
            let mut rest = w.state.groups[&original].tab_ids.clone();
            w.act(Action::MoveTabs {
                tabs: rest.clone(),
                window: target.clone(),
                before: None,
            });
            if !newest && rest.len() > 1 {
                w.close(&[&rest.remove(0)]);
            }
            for _ in &closed {
                w.act(if newest {
                    Action::ReopenClosed {
                        window: Some(source.clone()),
                    }
                } else {
                    Action::RestoreClosed {
                        id: w.state.closed.tabs[0].id.clone(),
                        window: Some(source.clone()),
                    }
                });
                check_invariants(&w.state);
            }
            let here: Vec<_> = w
                .state
                .groups
                .values()
                .filter(|g| g.window_id == source)
                .collect();
            assert_eq!(here.len(), 1, "mask={mask}, newest={newest}, {here:?}");
            let back: Vec<_> = here[0]
                .tab_ids
                .iter()
                .map(|id| w.state.tabs[id].url.clone())
                .collect();
            assert_eq!(back, pages);
            for entry in &w.state.closed.tabs {
                assert_eq!(entry.window_id, target);
                assert_eq!(entry.group.as_ref().unwrap().id, original);
            }
            assert_eq!(w.state.groups[&original].window_id, target);
            assert_eq!(w.state.groups[&original].tab_ids, rest);
        }
    }
}

struct Layout {
    windows: [WindowId; 2],
    home: ProfileId,
    work: ProfileId,
    folder: GroupId,
    anchor: TabId,
}

fn walk(w: &mut World, layout: &Layout, depth: usize) {
    check_invariants(&w.state);
    let mut selected = Vec::new();
    for url in ["https://a.test/", "https://c.test/"] {
        let mut live = w.state.tabs.values().filter(|t| t.url == url);
        let closed = w
            .state
            .closed
            .tabs
            .iter()
            .filter(|c| c.tab.url == url)
            .count();
        if let Some(tab) = live.next() {
            assert_eq!(closed, 0);
            assert!(live.all(|copy| tab.is_pinned() && copy.pin_key() == tab.pin_key()));
            selected.push(tab.id.clone());
        } else {
            assert_eq!(closed, 1);
        }
    }
    if depth == 0 {
        return;
    }
    let mut actions = Vec::new();
    if !w.state.closed.tabs.is_empty() {
        actions.push(Action::ReopenClosed { window: None });
    }
    if let [a, c] = selected.as_slice() {
        let lead = &w.state.tabs[a];
        let window = &lead.window_id;
        let pinned = lead.is_pinned();
        assert_eq!(w.state.tabs[c].window_id, *window);
        assert_eq!(w.state.tabs[c].profile_id, lead.profile_id);
        assert_eq!(w.state.tabs[c].is_pinned(), pinned);
        actions.push(Action::PinTabs {
            tabs: selected.clone(),
            pin: (!pinned).then_some(TabPin::Row),
        });
        if !pinned {
            let other = usize::from(window == &layout.windows[0]);
            let profile = if lead.profile_id == layout.home {
                &layout.work
            } else {
                &layout.home
            };
            actions.extend([
                Action::MoveTabs {
                    tabs: vec![c.clone(), a.clone()],
                    window: window.clone(),
                    before: None,
                },
                Action::MoveTabs {
                    tabs: selected.clone(),
                    window: layout.windows[other].clone(),
                    before: None,
                },
                Action::MoveTabsToProfile {
                    tabs: selected.clone(),
                    profile: profile.clone(),
                    before: None,
                    background: false,
                },
                Action::CloseTabs {
                    tabs: selected.clone(),
                    last_closes_window: false,
                },
            ]);
            if window == &layout.windows[0] {
                actions.push(Action::DropTabsInProfile {
                    tabs: selected,
                    profile: layout.work.clone(),
                    before: Some(layout.anchor.clone()),
                    lane: ProfileLane::List(Some(layout.folder.clone())),
                });
            }
        }
    }
    for action in actions {
        let before = w.state.clone();
        w.act(action);
        walk(w, layout, depth - 1);
        w.state = before;
    }
}

#[test]
fn every_four_step_mix_of_moves_pins_closes_and_undos_keeps_each_page() {
    let mut w = World::new();
    let windows = [w.open(), w.open()];
    let home = w.default_profile();
    let work = w.create_profile("Work");
    for name in ["a", "b", "c"] {
        w.open_tab(&windows[0], &format!("https://{name}.test/"));
    }
    w.open_tab(&windows[1], "https://outside.test/");
    let anchor = w.tab_in(&windows[0], &work, "https://work.test/");
    let folder = folder(&mut w, vec![anchor.clone()]);
    walk(
        &mut w,
        &Layout {
            windows,
            home,
            work,
            folder,
            anchor,
        },
        4,
    );
}
