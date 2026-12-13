mod common;

use ardia_state::actions::Action;
use ardia_state::model::PageKind;
use ardia_state::settings::SettingsPatch;
use ardia_state::tab_share::{open_tabs_by_use, shared_view, tabs_handed_over};
use ardia_state::windows::WindowKind;
use ardia_state::{GroupId, TabId, WindowId};
use common::{World, check_invariants};

fn share(w: &mut World, on: bool) {
    w.act(Action::UpdateSettings {
        patch: SettingsPatch::new().set("shareTabsAcrossWindows", on),
        from_sync: false,
    });
}

fn listed(w: &World, win: &WindowId) -> Vec<String> {
    w.order(win)
        .iter()
        .map(|id| &w.state.tabs[id])
        .filter(|t| t.pin.is_none() && !t.url.is_empty())
        .map(|t| t.url.clone())
        .collect()
}

fn copy_of(w: &World, win: &WindowId, url: &str) -> Option<TabId> {
    w.order(win)
        .into_iter()
        .find(|id| w.state.tabs[id].url == url)
}

#[test]
fn a_tab_opened_in_one_window_is_listed_in_every_window() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let page = w.open_tab(&a, "page.com");
    assert_eq!(listed(&w, &b), ["https://page.com"]);
    let copy = copy_of(&w, &b, "https://page.com").unwrap();
    assert_ne!(copy, page);
    assert_eq!(
        w.state.tabs[&copy].page.kind,
        PageKind::Frozen {
            holder: page.clone()
        },
        "the copy shows the page the other window holds"
    );
    assert_eq!(w.state.tabs[&copy].pin_key(), page.as_str());
    w.close(&[&page]);
    assert!(listed(&w, &b).is_empty(), "closing it closes it everywhere");
    check_invariants(&w.state);
}

#[test]
fn without_sharing_each_window_keeps_its_own_tabs() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    w.open_tab(&a, "page.com");
    assert!(listed(&w, &b).is_empty());
    check_invariants(&w.state);
}

#[test]
fn turning_sharing_on_merges_the_lists_and_off_keeps_one_of_each() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    w.open_tab(&a, "one.com");
    w.open_tab(&b, "two.com");
    share(&mut w, true);
    assert_eq!(listed(&w, &a), ["https://one.com", "https://two.com"]);
    assert_eq!(listed(&w, &b), ["https://one.com", "https://two.com"]);
    share(&mut w, false);
    let total = listed(&w, &a).len() + listed(&w, &b).len();
    assert_eq!(total, 2, "each shared tab survives once");
    assert!(
        w.state
            .tabs
            .values()
            .all(|t| t.pin_key.is_none() && !matches!(t.page.kind, PageKind::Frozen { .. }))
    );
    check_invariants(&w.state);
}

#[test]
fn closing_a_window_hands_its_tabs_to_the_next_window() {
    for on in [true, false] {
        let mut w = World::new();
        let a = w.open();
        let page = w.open_tab(&a, "page.com");
        let work = w
            .act(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .profile
            .unwrap();
        let b = w
            .act(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: Some(work),
                url: None,
                frame: None,
            })
            .window
            .unwrap();
        share(&mut w, on);
        assert_eq!(tabs_handed_over(&w.state, &a).len(), usize::from(on));
        w.act(Action::CloseWindow { window: a.clone() });
        assert!(!w.state.windows.contains_key(&a));
        assert_eq!(
            w.state.tabs.get(&page).map(|t| t.window_id.clone()),
            on.then(|| b.clone()),
            "the heir window takes the tab only when tabs are shared"
        );
        check_invariants(&w.state);
    }
}

#[test]
fn search_and_start_rows_list_a_shared_tab_once() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let page = w.open_tab(&a, "page.com");
    let profile = w.state.windows[&b].profile_id.clone();
    let rows: Vec<String> = open_tabs_by_use(&w.state, &profile, &b)
        .into_iter()
        .filter(|(t, _)| !t.url.is_empty())
        .map(|(t, _)| t.url.clone())
        .collect();
    assert_eq!(rows, ["https://page.com"]);
    let view = shared_view(&w.state, &b).unwrap();
    let copy = copy_of(&w, &b, "https://page.com").unwrap();
    assert!(view.elsewhere(&w.state.tabs[&page]));
    assert!(!view.elsewhere(&w.state.tabs[&copy]));
    assert_eq!(
        view.last_used(&w.state.tabs[&copy]),
        w.state.tabs[&page]
            .last_active_at
            .max(w.state.tabs[&copy].last_active_at)
    );
}

#[test]
fn splitting_a_shared_copy_pulls_the_live_page_into_the_split() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let page = w.open_tab(&a, "page.com");
    let other = w.open_tab(&b, "other.com");
    let copy = copy_of(&w, &b, "https://page.com").unwrap();
    assert!(w.state.tabs[&page].page.has_page());
    let split = w
        .act(Action::SplitTabs {
            tabs: vec![copy.clone(), other],
            orientation: ardia_state::model::Orientation::Horizontal,
        })
        .split
        .unwrap();
    let panes = w.state.splits[&split].tab_ids();
    assert!(panes.contains(&page), "{panes:?}");
    assert!(!panes.contains(&copy));
    assert!(!w.state.tabs.contains_key(&copy), "the copy is gone");
    assert_eq!(w.state.tabs[&page].window_id, b);
    assert!(w.state.tabs[&page].page.has_page());
    check_invariants(&w.state);
}

#[test]
fn clearing_a_window_keeps_the_shared_copy_of_a_tab_that_plays_sound_in_another_window() {
    let mut w = World::new();
    let a = w.open();
    let song = w.open_tab(&a, "https://music.com/");
    w.open_tab(&a, "https://other.com/");
    share(&mut w, true);
    let b = w.open();
    let copy = w
        .order(&b)
        .into_iter()
        .find(|t| w.state.tabs[t].pin_key() == song.as_str() && *t != song)
        .expect("the second window lists a copy of the tab");
    assert_eq!(
        w.state.tabs[&copy].page.kind,
        PageKind::Frozen {
            holder: song.clone()
        }
    );
    w.act(Action::UpdatePage {
        tab: song.clone(),
        update: ardia_state::actions::PageUpdate {
            audible: Some(true),
            ..Default::default()
        },
    });
    w.act(Action::ClearUnpinned { window: b });
    assert!(
        w.state.tabs.contains_key(&copy),
        "the playing tab's copy isn't cleared"
    );
    assert!(w.state.tabs.contains_key(&song));
    check_invariants(&w.state);
}

#[test]
fn shared_unpinned_tab_page_updates_propagate_to_frozen_mirror() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let page = w.open_tab(&a, "page.com");
    let copy = copy_of(&w, &b, "https://page.com").expect("frozen mirror in window 2");
    assert_eq!(
        w.state.tabs[&copy].page.kind,
        PageKind::Frozen {
            holder: page.clone()
        }
    );
    w.act(Action::UpdatePage {
        tab: page.clone(),
        update: ardia_state::actions::PageUpdate {
            title: Some("New Page Title".into()),
            favicon: Some(Some("https://page.com/icon.png".into())),
            security: Some(ardia_state::tabs::SecurityState::Secure),
            ..Default::default()
        },
    });
    for tab_id in [&page, &copy] {
        let tab = &w.state.tabs[tab_id];
        assert_eq!(tab.title, "New Page Title");
        assert_eq!(tab.favicon.as_deref(), Some("https://page.com/icon.png"));
        assert_eq!(tab.live.security, ardia_state::tabs::SecurityState::Secure);
    }
    check_invariants(&w.state);
}

struct Folders {
    outer: GroupId,
    inner: GroupId,
    outer_copy: GroupId,
    inner_copy: GroupId,
    blank: TabId,
}

fn folders_in_two_windows(w: &mut World) -> Folders {
    let a = w.open();
    share(w, true);
    let outer_page = w.open_tab(&a, "outer.com");
    let inner_page = w.open_tab(&a, "inner.com");
    let blank = w
        .act(Action::NewTab {
            window: a.clone(),
            tab: ardia_state::actions::NewTab::default(),
        })
        .tab
        .expect("a New Tab");
    let outer = w
        .act(Action::CreateGroup {
            tabs: vec![outer_page],
            name: "Outer".into(),
        })
        .group
        .expect("the outer folder");
    let inner = w
        .act(Action::CreateGroup {
            tabs: vec![inner_page, blank.clone()],
            name: "Inner".into(),
        })
        .group
        .expect("the inner folder");
    let b = w.open();
    let copy_group = |w: &World, page: &str| {
        let copy = copy_of(w, &b, page).expect("a copy in the second window");
        w.state
            .group_of(copy.as_str())
            .expect("a folder copy")
            .id
            .clone()
    };
    let outer_copy = copy_group(w, "https://outer.com");
    let inner_copy = copy_group(w, "https://inner.com");
    Folders {
        outer,
        inner,
        outer_copy,
        inner_copy,
        blank,
    }
}

fn move_folder(w: &mut World, group: &GroupId, parent: Option<&GroupId>) {
    w.act(Action::MoveGroup {
        group: group.clone(),
        before: None,
        pinned: false,
        parent: parent.cloned(),
    });
}

#[test]
fn a_folder_nested_in_another_window_brings_its_new_tab_into_the_outer_folder() {
    let mut w = World::new();
    let f = folders_in_two_windows(&mut w);
    move_folder(&mut w, &f.inner_copy, Some(&f.outer_copy));
    check_invariants(&w.state);
    assert_eq!(w.state.groups[&f.inner].parent_id.as_ref(), Some(&f.outer));
    assert!(w.state.groups[&f.outer].tab_ids.contains(&f.blank));
    w.act(Action::CloseGroup { group: f.outer });
    assert!(
        w.state.tab(f.blank.as_str()).is_none(),
        "the New Tab closes with its folders"
    );
    assert!(!w.state.groups.contains_key(&f.inner));
    check_invariants(&w.state);
}

#[test]
fn a_folder_moved_back_out_in_another_window_takes_its_new_tab_out_of_the_outer_folder() {
    let mut w = World::new();
    let f = folders_in_two_windows(&mut w);
    move_folder(&mut w, &f.inner_copy, Some(&f.outer_copy));
    move_folder(&mut w, &f.inner_copy, None);
    check_invariants(&w.state);
    assert_eq!(w.state.groups[&f.inner].parent_id, None);
    assert!(!w.state.groups[&f.outer].tab_ids.contains(&f.blank));
    assert!(w.state.groups[&f.inner].tab_ids.contains(&f.blank));
    w.act(Action::CloseGroup { group: f.outer });
    assert!(
        w.state.tab(f.blank.as_str()).is_some(),
        "the New Tab stays with its own folder"
    );
    assert!(w.state.groups.contains_key(&f.inner));
    check_invariants(&w.state);
}

#[test]
fn a_folder_moved_back_out_in_another_window_takes_out_a_new_tab_held_by_its_blank_only_child() {
    let mut w = World::new();
    let f = folders_in_two_windows(&mut w);
    w.act(Action::GroupTabs {
        tabs: vec![f.blank.clone()],
        name: "Blank only".into(),
        pinned: false,
    });
    let child = w
        .state
        .groups
        .values()
        .find(|g| g.name == "Blank only")
        .map(|g| g.id.clone())
        .expect("the blank-only folder");
    assert_eq!(w.state.groups[&child].parent_id.as_ref(), Some(&f.inner));
    move_folder(&mut w, &f.inner_copy, Some(&f.outer_copy));
    check_invariants(&w.state);
    assert!(w.state.groups[&f.outer].tab_ids.contains(&f.blank));
    move_folder(&mut w, &f.inner_copy, None);
    check_invariants(&w.state);
    assert_eq!(w.state.groups[&f.inner].parent_id, None);
    assert!(!w.state.groups[&f.outer].tab_ids.contains(&f.blank));
    assert!(w.state.groups[&f.inner].tab_ids.contains(&f.blank));
    assert!(w.state.groups[&child].tab_ids.contains(&f.blank));
    w.act(Action::CloseGroup { group: f.outer });
    assert!(
        w.state.tab(f.blank.as_str()).is_some(),
        "the New Tab stays with its own folder"
    );
    assert!(w.state.groups.contains_key(&child));
    check_invariants(&w.state);
}

#[test]
fn an_outer_folder_ungrouped_in_another_window_lets_go_of_the_nested_folder_s_new_tab() {
    let mut w = World::new();
    let f = folders_in_two_windows(&mut w);
    move_folder(&mut w, &f.inner_copy, Some(&f.outer_copy));
    w.act(Action::Ungroup {
        group: f.outer_copy.clone(),
    });
    check_invariants(&w.state);
    assert!(!w.state.groups.contains_key(&f.outer));
    assert_eq!(w.state.groups[&f.inner].parent_id, None);
    assert!(w.state.groups[&f.inner].tab_ids.contains(&f.blank));
}

#[test]
fn sleeping_a_shared_tab_or_frozen_copy_keeps_it_asleep_and_discarded() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let stay = w.open_tab(&a, "stay.com");
    let page = w.open_tab(&a, "sleep.com");
    let copy = copy_of(&w, &b, "https://sleep.com").unwrap();
    w.act(Action::ActivateTab { tab: stay.clone() });
    w.act(Action::SleepTabs {
        tabs: vec![page.clone()],
    });
    assert_eq!(w.state.tabs[&page].page.kind, PageKind::Asleep);
    assert!(w.state.tabs[&page].live.discarded);
    assert_eq!(w.state.tabs[&copy].page.kind, PageKind::Asleep);
    w.open_tab(&a, "another.com");
    assert_eq!(w.state.tabs[&page].page.kind, PageKind::Asleep);
    assert_eq!(w.state.tabs[&copy].page.kind, PageKind::Asleep);
    w.act(Action::ActivateTab { tab: page.clone() });
    w.act(Action::UpdatePage {
        tab: page.clone(),
        update: ardia_state::actions::PageUpdate {
            url: Some("https://sleep.com".into()),
            ..Default::default()
        },
    });
    w.act(Action::ActivateTab { tab: stay });
    assert_eq!(
        w.state.tabs[&copy].page.kind,
        PageKind::Frozen {
            holder: page.clone()
        }
    );
    w.act(Action::SleepTabs {
        tabs: vec![copy.clone()],
    });
    assert_eq!(w.state.tabs[&page].page.kind, PageKind::Asleep);
    assert!(w.state.tabs[&page].live.discarded);
    assert_eq!(w.state.tabs[&copy].page.kind, PageKind::Asleep);
    check_invariants(&w.state);
}

#[test]
fn closing_an_active_shared_tab_does_not_let_a_background_window_steal_the_successor() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let _first = w.open_tab(&a, "first.com");
    let _second = w.open_tab(&a, "second.com");
    let extras: Vec<TabId> = w
        .state
        .tabs
        .values()
        .filter(|t| t.url.is_empty())
        .map(|t| t.id.clone())
        .collect();
    if !extras.is_empty() {
        w.act(Action::CloseTabs {
            tabs: extras,
            last_closes_window: false,
        });
    }
    let copy_second = copy_of(&w, &b, "https://second.com").unwrap();
    w.act(Action::ActivateTab { tab: copy_second });
    let a_second_before = copy_of(&w, &a, "https://second.com").unwrap();
    w.act(Action::ActivateTab {
        tab: a_second_before,
    });
    let a_second = copy_of(&w, &a, "https://second.com").unwrap();
    let a_first = copy_of(&w, &a, "https://first.com").unwrap();
    assert!(w.state.tabs[&a_first].page.has_page());
    assert_eq!(w.state.windows[&a].active_tab(), Some(&a_second));
    let b_second = copy_of(&w, &b, "https://second.com").unwrap();
    assert_eq!(w.state.windows[&b].active_tab(), Some(&b_second));
    w.close(&[&a_second]);
    let kept_a = copy_of(&w, &a, "https://first.com").unwrap();
    let kept_b = copy_of(&w, &b, "https://first.com").unwrap();
    assert!(w.state.tabs[&kept_a].page.has_page());
    assert_eq!(w.state.windows[&a].active_tab(), Some(&kept_a));
    assert_eq!(
        w.state.tabs[&kept_b].page.kind,
        PageKind::Frozen { holder: kept_a }
    );
    assert_eq!(w.state.windows[&b].active_tab(), Some(&kept_b));
    check_invariants(&w.state);
}

#[test]
fn moving_a_shared_tab_or_group_between_windows_hands_off_without_deleting_or_closing_source() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let one = w.open_tab(&a, "one.com");
    let two = w.open_tab(&a, "two.com");
    let blanks: Vec<TabId> = w
        .state
        .tabs
        .values()
        .filter(|t| t.url.is_empty())
        .map(|t| t.id.clone())
        .collect();
    if !blanks.is_empty() {
        w.act(Action::CloseTabs {
            tabs: blanks,
            last_closes_window: false,
        });
    }
    w.act(Action::MoveTab {
        tab: two,
        window: b.clone(),
        index: usize::MAX,
    });
    assert!(w.state.windows.contains_key(&a));
    assert_eq!(listed(&w, &a), ["https://one.com", "https://two.com"]);
    assert_eq!(listed(&w, &b), ["https://one.com", "https://two.com"]);
    let b_two = copy_of(&w, &b, "https://two.com").unwrap();
    let a_two = copy_of(&w, &a, "https://two.com").unwrap();
    assert!(w.state.tabs[&b_two].page.has_page());
    assert_eq!(
        w.state.tabs[&a_two].page.kind,
        PageKind::Frozen { holder: b_two }
    );
    let grp = w
        .act(Action::CreateGroup {
            tabs: vec![one],
            name: "Docs".into(),
        })
        .group
        .unwrap();
    w.act(Action::MoveGroupToWindow {
        group: grp,
        window: b.clone(),
    });
    assert_eq!(listed(&w, &a), ["https://one.com", "https://two.com"]);
    assert_eq!(listed(&w, &b), ["https://one.com", "https://two.com"]);
    let b_one = copy_of(&w, &b, "https://one.com").unwrap();
    assert!(w.state.tabs[&b_one].page.has_page());
    let work = w
        .act(Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .profile
        .unwrap();
    let c = w
        .act(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(work),
            url: None,
            frame: None,
        })
        .window
        .unwrap();
    w.act(Action::MoveTab {
        tab: b_one,
        window: c.clone(),
        index: usize::MAX,
    });
    assert_eq!(listed(&w, &c), ["https://one.com", "https://two.com"]);
    let c_one = copy_of(&w, &c, "https://one.com").unwrap();
    assert!(w.state.tabs[&c_one].page.has_page());
    check_invariants(&w.state);
}

#[test]
fn muting_zooming_and_live_updates_sync_across_shared_copies_on_fast_path() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let page = w.open_tab(&a, "media.com");
    let copy = copy_of(&w, &b, "https://media.com").unwrap();
    w.act(Action::SetMuted {
        tab: copy.clone(),
        muted: true,
    });
    assert!(w.state.tabs[&page].muted);
    assert!(w.state.tabs[&copy].muted);
    w.act(Action::SetZoom {
        tab: copy.clone(),
        zoom: 1.5,
    });
    assert!((w.state.tabs[&page].zoom - 1.5).abs() < 1e-6);
    assert!((w.state.tabs[&copy].zoom - 1.5).abs() < 1e-6);
    let out = w.act(Action::UpdatePage {
        tab: page.clone(),
        update: ardia_state::actions::PageUpdate {
            title: Some("Track 1".into()),
            audible: Some(true),
            loading: Some(true),
            unread_count: Some(3),
            can_go_back: Some(true),
            can_go_forward: Some(true),
            blocked_requests: Some(4),
            theme_color: Some(Some([0x11, 0x22, 0x33, 0xFF].into())),
            ..Default::default()
        },
    });
    assert!(out.changes.page_details_only);
    assert!(!out.changes.progress_only);
    let mirror = &w.state.tabs[&copy];
    assert_eq!(mirror.title, "Track 1");
    assert!(mirror.live.audible);
    assert!(mirror.live.loading);
    assert_eq!(mirror.live.unread_count, 3);
    assert!(mirror.live.can_go_back);
    assert!(mirror.live.can_go_forward);
    assert_eq!(mirror.live.blocked_requests, 4);
    assert_eq!(
        mirror.live.theme_color,
        Some([0x11, 0x22, 0x33, 0xFF].into())
    );
    let tick = w.act(Action::UpdatePage {
        tab: page.clone(),
        update: ardia_state::actions::PageUpdate {
            progress: Some(0.5),
            ..Default::default()
        },
    });
    assert!(tick.changes.page_details_only);
    assert!(tick.changes.progress_only);
    assert_eq!(tick.changes.tabs, vec![page]);
    check_invariants(&w.state);
}

#[test]
fn closing_a_frozen_shared_tab_or_group_keeps_the_holders_restore_id() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let page = w.open_tab(&a, "hist.com");
    let copy = copy_of(&w, &b, "https://hist.com").unwrap();
    w.close(&[&copy]);
    let entry = w.state.closed.tabs.first().expect("closed tab entry");
    assert_eq!(entry.restore_from.as_deref(), Some(page.as_str()));

    let g1 = w.open_tab(&a, "g1.com");
    let g2 = w.open_tab(&a, "g2.com");
    w.act(Action::CreateGroup {
        tabs: vec![g1.clone(), g2.clone()],
        name: "Bundle".into(),
    });
    let b_group = w
        .state
        .groups
        .values()
        .find(|g| g.window_id == b && g.name == "Bundle")
        .map(|g| g.id.clone())
        .unwrap();
    w.act(Action::CloseGroup { group: b_group });
    let closed_group = w.state.closed.groups.first().expect("closed group entry");
    let ids = closed_group.tab_ids.as_ref().expect("restore ids");
    assert!(ids.contains(&g1.to_string()));
    assert!(ids.contains(&g2.to_string()));
    check_invariants(&w.state);
}

#[test]
fn hydrating_shared_tabs_clears_saved_asleep_copies_and_mirrors_lists() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    w.open_tab(&a, "one.com");
    w.open_tab(&a, "two.com");
    let doc = match w.state.to_session_value() {
        serde_json::Value::Object(doc) => doc,
        other => panic!("session is not an object: {other}"),
    };
    let (data, _) = ardia_state::persistence::session::session_from_doc(
        doc,
        ardia_state::persistence::session::LoadOptions::default(),
    );
    let (hydrated, _) = ardia_state::BrowserState::hydrate(data, 10_000);
    let b_tabs: Vec<&ardia_state::tabs::Tab> = hydrated.windows[&b]
        .tab_ids
        .iter()
        .filter_map(|id| hydrated.tabs.get(id).map(|t| &**t))
        .filter(|t| !t.url.is_empty())
        .collect();
    assert_eq!(b_tabs.len(), 2);
    assert!(b_tabs.iter().all(|t| !t.page.is_asleep()));
    check_invariants(&hydrated);
}

#[test]
fn duplicate_cleanup_keeps_a_shared_tab_shown_in_another_window() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    let stay = w.open_tab(&a, "stay.com");
    let first = w.open_tab(&a, "dup.com");
    let second = w.open_tab(&a, "dup.com");
    let b_first = w
        .order(&b)
        .into_iter()
        .find(|id| w.state.tabs[id].pin_key() == first.as_str())
        .unwrap();
    w.act(Action::ActivateTab { tab: b_first });
    w.act(Action::ActivateTab {
        tab: second.clone(),
    });
    w.act(Action::ActivateTab { tab: stay });
    let dups = ardia_state::duplicate_tabs::duplicate_tab_ids(&w.state, a.as_str());
    assert_eq!(dups, vec![second]);
    check_invariants(&w.state);
}

#[test]
fn closing_a_popover_or_command_bar_does_not_cancel_an_in_flight_handoff() {
    let mut w = World::new();
    let a = w.open();
    let b = w.open();
    share(&mut w, true);
    w.open_tab(&a, "page.com");
    w.act(Action::SetPopover {
        window: b.clone(),
        popover: Some(ardia_state::windows::Popover::Custom("search".into())),
    });
    w.act(Action::SetCommandBar {
        window: b.clone(),
        state: ardia_state::windows::CommandBarState {
            open: true,
            initial_text: "page".into(),
            ..Default::default()
        },
    });
    let copy = copy_of(&w, &b, "https://page.com").unwrap();
    let mut handoffs = ardia_state::pin_handoff::PinHandoffs::<u8>::default();
    let begun = w.state.clone();
    let request = handoffs.begin(&begun, &copy).unwrap();
    w.act(Action::SetPopover {
        window: b.clone(),
        popover: None,
    });
    w.act(Action::SetCommandBar {
        window: b,
        state: ardia_state::windows::CommandBarState::default(),
    });
    handoffs.note_windows(&w.state, &begun);
    assert!(handoffs.is_current(&request, &w.state));
}
