use crate::common::{World, check_invariants};
use ardia_state::actions::Action;
use ardia_state::model::PageKind;
use ardia_state::tab_share::{open_tabs_by_use, shared_view, tabs_handed_over};
use ardia_state::windows::WindowKind;
use ardia_state::{GroupId, TabId, WindowId};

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
    w.set_setting("shareTabsAcrossWindows", true);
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
    w.set_setting("shareTabsAcrossWindows", true);
    assert_eq!(listed(&w, &a), ["https://one.com", "https://two.com"]);
    assert_eq!(listed(&w, &b), ["https://one.com", "https://two.com"]);
    w.set_setting("shareTabsAcrossWindows", false);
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
        w.set_setting("shareTabsAcrossWindows", on);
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
    w.set_setting("shareTabsAcrossWindows", true);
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
    w.set_setting("shareTabsAcrossWindows", true);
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
    w.set_setting("shareTabsAcrossWindows", true);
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
    w.set_setting("shareTabsAcrossWindows", true);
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
    w.set_setting("shareTabsAcrossWindows", true);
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
fn merge_keeps_live_owners_and_the_destination_selection() {
    let mut w = World::new();
    let target = w.open();
    let source = w.open();
    w.set_setting("shareTabsAcrossWindows", true);
    let active = w.open_tab(&target, "https://here.example/");
    let page = w.open_tab(&source, "https://there.example/");
    let copy = copy_of(&w, &target, &w.state.tabs[&page].url).expect("shared copy in destination");
    w.act(Action::SelectTabs {
        window: target.clone(),
        tabs: vec![copy.clone(), active.clone()],
    });
    let before = w.state.tabs[&page].clone();
    w.act(Action::MergeAllWindows {
        window: target.clone(),
    });
    assert_eq!(w.active(&target), active);
    assert_eq!(
        w.state.windows[&target].chrome.selection_anchor.as_ref(),
        Some(&page)
    );
    assert!(!w.state.tabs.contains_key(&copy));
    assert_eq!(w.state.tabs[&page].window_id, target);
    assert_eq!(w.state.tabs[&page].page, before.page);
    assert_eq!(w.state.tabs[&page].last_active_at, before.last_active_at);
    check_invariants(&w.state);
}

#[test]
fn merge_preserves_background_tabs_across_profiles_and_leaves_private_windows_alone() {
    let mut w = World::new();
    let target = w.open();
    let active = w.open_tab(&target, "https://here.example/");
    let a = w.open();
    let sleeping = w.open_tab(&a, "https://sleep.example/");
    let other = w.open_tab(&a, "https://other.example/");
    let group = w
        .act(Action::CreateGroup {
            tabs: vec![sleeping.clone(), other],
            name: "Reading".into(),
        })
        .group
        .unwrap();
    w.act(Action::SleepTabs {
        tabs: vec![sleeping.clone()],
    });
    let profile = w.create_profile("Work");
    let b = w
        .act(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(profile),
            url: None,
            frame: None,
        })
        .window
        .unwrap();
    let left = w.open_tab(&b, "https://left.example/");
    let right = w.open_tab(&b, "https://right.example/");
    w.act(Action::SplitTabs {
        tabs: vec![left.clone(), right],
        orientation: ardia_state::model::Orientation::Horizontal,
    });
    let private = w
        .act(Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile: None,
            url: None,
            frame: None,
        })
        .window
        .unwrap();
    let before = w.state.clone();
    assert!(before.tabs[&sleeping].page.is_asleep());
    let out = w.act(Action::MergeAllWindows {
        window: target.clone(),
    });
    assert_eq!(out.closed_windows.len(), 2);
    assert_eq!(w.active(&target), active);
    assert_eq!(
        w.state.windows[&target].profile_id,
        before.windows[&target].profile_id
    );
    assert_eq!(w.order(&private), before.windows[&private].tab_ids);
    assert_eq!(w.state.closed.tabs.len(), before.closed.tabs.len());
    assert_eq!(w.state.closed.windows.len(), before.closed.windows.len());
    assert_eq!(w.state.groups[&group].window_id, target);
    assert_eq!(w.state.split_of(left.as_str()).unwrap().window_id, target);
    let tab = &w.state.tabs[&sleeping];
    assert_eq!(tab.page, before.tabs[&sleeping].page);
    assert!(tab.live.discarded);
    assert_eq!(tab.last_active_at, before.tabs[&sleeping].last_active_at);
    check_invariants(&w.state);
    w.act(Action::ActivateTab {
        tab: sleeping.clone(),
    });
    assert!(!w.state.tabs[&sleeping].page.is_asleep());
    assert_eq!(w.active(&target), sleeping);
}

#[test]
fn merge_keeps_the_live_pin_and_a_single_move_still_activates() {
    let mut w = World::new();
    let source = w.open();
    let pin = w.open_tab(&source, "https://mail.example/");
    w.set_pin(&pin, Some(ardia_state::model::TabPin::Row));
    let target = w.open();
    let active = w.open_tab(&target, "https://here.example/");
    w.act(Action::MergeAllWindows {
        window: target.clone(),
    });
    assert_eq!(w.active(&target), active);
    assert_eq!(w.state.tabs[&pin].window_id, target);
    assert_eq!(
        w.order(&target)
            .iter()
            .filter(|id| w.state.tabs[*id].is_pinned())
            .count(),
        1
    );
    let next = w.open();
    let tab = w.open_tab(&next, "https://moving.example/");
    w.act(Action::MoveTab {
        tab: tab.clone(),
        window: target.clone(),
        index: usize::MAX,
    });
    assert_eq!(w.active(&target), tab);
    check_invariants(&w.state);
}
