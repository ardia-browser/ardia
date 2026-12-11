mod common;

use ardia_state::actions::{Action, NewTab, Outcome};
use ardia_state::groups::GroupColor;
use ardia_state::ids::{ProfileId, TabId, WindowId};
use ardia_state::model::{Orientation, PageKind, TabPin};
use ardia_state::saved_layout::{
    LayoutFolder, LayoutGroup, LayoutPin, LayoutSlot, LayoutSplit, LayoutTab, MAX_LAYOUT_TABS,
    SavedLayout,
};
use ardia_state::windows::WindowKind;
use common::{World, check_invariants, reloaded};

fn page(site: &str) -> LayoutTab {
    LayoutTab {
        url: format!("https://{site}/"),
        title: format!("{site} title"),
        favicon: Some(format!("https://{site}/favicon.ico")),
        ..LayoutTab::default()
    }
}

fn pinned(site: &str, pin: LayoutPin) -> LayoutTab {
    LayoutTab {
        pin: Some(pin),
        pinned_url: Some(format!("https://{site}/")),
        ..page(site)
    }
}

fn grouped(site: &str, group: usize) -> LayoutTab {
    LayoutTab {
        group: Some(group),
        ..page(site)
    }
}

fn shape(mut layout: SavedLayout) -> SavedLayout {
    layout.window = None;
    layout.profile = None;
    for tab in &mut layout.tabs {
        tab.id = None;
        tab.pin_key = None;
        tab.profile = None;
    }
    for group in &mut layout.groups {
        group.id = None;
    }
    for folder in &mut layout.folders {
        folder.id = None;
    }
    for split in &mut layout.splits {
        split.id = None;
    }
    layout
}

fn restore(w: &mut World, window: &WindowId, layout: SavedLayout, close_others: bool) -> Outcome {
    w.act(Action::RestoreLayout {
        window: window.clone(),
        layout: Box::new(layout),
        close_others,
    })
}

fn pins(w: &World, window: &WindowId) -> Vec<TabId> {
    w.order(window)
        .into_iter()
        .filter(|t| w.state.in_pinned_container(t.as_str()))
        .collect()
}

fn whole_layout() -> SavedLayout {
    SavedLayout {
        tabs: vec![
            LayoutTab {
                folder: Some(0),
                ..pinned("mail.example", LayoutPin::Tile)
            },
            LayoutTab {
                folder: Some(0),
                ..pinned("chat.example", LayoutPin::Tile)
            },
            pinned("music.example", LayoutPin::Tile),
            pinned("docs.example", LayoutPin::Row),
            LayoutTab {
                pinned_url: Some("https://news.example/".into()),
                ..grouped("news.example", 0)
            },
            grouped("tracker.example", 1),
            grouped("spec-a.example", 2),
            grouped("spec-b.example", 2),
            page("search.example"),
            page("maps.example"),
        ],
        groups: vec![
            LayoutGroup {
                name: "Reading".into(),
                pinned: true,
                ..LayoutGroup::default()
            },
            LayoutGroup {
                name: "Work".into(),
                color: Some(GroupColor::Blue),
                icon: Some("🐜".into()),
                ..LayoutGroup::default()
            },
            LayoutGroup {
                name: "Specs".into(),
                collapsed: true,
                parent: Some(1),
                ..LayoutGroup::default()
            },
        ],
        folders: vec![LayoutFolder {
            id: None,
            name: "Inbox".into(),
        }],
        splits: vec![
            LayoutSplit {
                id: None,
                orientation: Orientation::Vertical,
                slots: vec![
                    LayoutSlot::Pane { size: 0.5, tab: 6 },
                    LayoutSlot::Pane { size: 0.5, tab: 7 },
                ],
            },
            LayoutSplit {
                id: None,
                orientation: Orientation::Horizontal,
                slots: vec![
                    LayoutSlot::Pane { size: 0.25, tab: 8 },
                    LayoutSlot::Pane { size: 0.75, tab: 9 },
                ],
            },
        ],
        active: Some(8),
        ..SavedLayout::default()
    }
}

#[test]
fn a_whole_layout_comes_back_in_one_step_and_reads_back_the_same() {
    let mut w = World::new();
    let win = w.open();
    let starter = w.order(&win);
    let layout = whole_layout();
    let outcome = restore(&mut w, &win, layout.clone(), true);
    let made = outcome.layout.expect("the restore reports what it made");
    assert_eq!(made.tabs.len(), layout.tabs.len());
    assert_eq!(made.groups.iter().flatten().count(), 3);
    assert_eq!(
        w.order(&win),
        made.tabs,
        "the window holds the layout in its order"
    );
    assert!(starter.iter().all(|t| !w.state.tabs.contains_key(t)));
    assert_eq!(w.active(&win), made.tabs[8]);
    assert_eq!(outcome.tab.as_ref(), Some(&made.tabs[8]));
    let read = SavedLayout::of(&w.state, &win, None).expect("the window's layout");
    assert_eq!(shape(read), shape(layout));
    check_invariants(&w.state);
    let back = reloaded(&w.state, w.now + 1);
    check_invariants(&back);
    assert_eq!(
        shape(SavedLayout::of(&back, &win, None).expect("the reloaded layout")),
        shape(whole_layout()),
        "the layout survives a relaunch"
    );
}

#[test]
fn restored_tabs_come_back_asleep_with_their_saved_titles_and_icons() {
    let mut w = World::new();
    let win = w.open();
    let made = restore(&mut w, &win, whole_layout(), true)
        .layout
        .expect("made")
        .tabs;
    for (id, spec) in made.iter().zip(whole_layout().tabs) {
        let tab = &w.state.tabs[id];
        assert_eq!(tab.page.kind, PageKind::Idle, "{} has no page yet", tab.url);
        assert!(!tab.page.has_page() && tab.page.navigation().is_none());
        assert_eq!(tab.url, spec.url);
        assert_eq!(tab.title, spec.title);
        assert_eq!(tab.favicon, spec.favicon);
    }
}

#[test]
fn a_layout_that_cannot_be_placed_changes_nothing() {
    let broken: Vec<(&str, SavedLayout)> = vec![
        ("no tabs", SavedLayout::default()),
        (
            "groups in a loop",
            SavedLayout {
                tabs: vec![page("a.example"), grouped("b.example", 0)],
                groups: vec![
                    LayoutGroup {
                        parent: Some(1),
                        ..LayoutGroup::default()
                    },
                    LayoutGroup {
                        parent: Some(0),
                        ..LayoutGroup::default()
                    },
                ],
                ..SavedLayout::default()
            },
        ),
        (
            "a missing group",
            SavedLayout {
                tabs: vec![page("a.example"), grouped("b.example", 3)],
                ..SavedLayout::default()
            },
        ),
        (
            "a missing parent",
            SavedLayout {
                tabs: vec![grouped("a.example", 0)],
                groups: vec![LayoutGroup {
                    parent: Some(4),
                    ..LayoutGroup::default()
                }],
                ..SavedLayout::default()
            },
        ),
        (
            "a tile in a group",
            SavedLayout {
                tabs: vec![LayoutTab {
                    group: Some(0),
                    ..pinned("a.example", LayoutPin::Tile)
                }],
                groups: vec![LayoutGroup::default()],
                ..SavedLayout::default()
            },
        ),
        (
            "a pinned row in an unpinned group",
            SavedLayout {
                tabs: vec![LayoutTab {
                    group: Some(0),
                    ..pinned("a.example", LayoutPin::Row)
                }],
                groups: vec![LayoutGroup::default()],
                ..SavedLayout::default()
            },
        ),
        (
            "a row in a folder",
            SavedLayout {
                tabs: vec![LayoutTab {
                    folder: Some(0),
                    ..pinned("a.example", LayoutPin::Row)
                }],
                folders: vec![LayoutFolder::default()],
                ..SavedLayout::default()
            },
        ),
        (
            "a split of one",
            SavedLayout {
                tabs: vec![page("a.example"), page("b.example")],
                splits: vec![LayoutSplit {
                    id: None,
                    orientation: Orientation::Horizontal,
                    slots: vec![LayoutSlot::Pane { size: 1.0, tab: 0 }],
                }],
                ..SavedLayout::default()
            },
        ),
        (
            "a split of a missing tab",
            SavedLayout {
                tabs: vec![page("a.example"), page("b.example")],
                splits: vec![LayoutSplit {
                    id: None,
                    orientation: Orientation::Horizontal,
                    slots: vec![
                        LayoutSlot::Pane { size: 0.5, tab: 0 },
                        LayoutSlot::Pane { size: 0.5, tab: 9 },
                    ],
                }],
                ..SavedLayout::default()
            },
        ),
        (
            "a tab in two splits",
            SavedLayout {
                tabs: vec![page("a.example"), page("b.example"), page("c.example")],
                splits: vec![
                    LayoutSplit {
                        id: None,
                        orientation: Orientation::Horizontal,
                        slots: vec![
                            LayoutSlot::Pane { size: 0.5, tab: 0 },
                            LayoutSlot::Pane { size: 0.5, tab: 1 },
                        ],
                    },
                    LayoutSplit {
                        id: None,
                        orientation: Orientation::Vertical,
                        slots: vec![
                            LayoutSlot::Pane { size: 0.5, tab: 1 },
                            LayoutSlot::Pane { size: 0.5, tab: 2 },
                        ],
                    },
                ],
                ..SavedLayout::default()
            },
        ),
        (
            "a profile that doesn't exist",
            SavedLayout {
                tabs: vec![LayoutTab {
                    profile: Some(ProfileId::new("nobody")),
                    ..page("a.example")
                }],
                ..SavedLayout::default()
            },
        ),
        (
            "a front tab past the end",
            SavedLayout {
                tabs: vec![page("a.example")],
                active: Some(1),
                ..SavedLayout::default()
            },
        ),
        (
            "too many tabs",
            SavedLayout {
                tabs: vec![page("a.example"); MAX_LAYOUT_TABS + 1],
                ..SavedLayout::default()
            },
        ),
    ];
    for (what, layout) in broken {
        let mut w = World::new();
        let win = w.open();
        w.open_tab(&win, "kept.example");
        let before = w.state.session_json();
        for close_others in [false, true] {
            let refused = w.try_act(Action::RestoreLayout {
                window: win.clone(),
                layout: Box::new(layout.clone()),
                close_others,
            });
            assert!(refused.is_err(), "{what} is refused");
            assert_eq!(w.state.session_json(), before, "{what} changed nothing");
        }
    }
}

#[test]
fn pins_already_in_the_window_are_reused_instead_of_doubled() {
    let mut w = World::new();
    let win = w.open();
    let tile = w.open_tab(&win, "a.example");
    let row = w.open_tab(&win, "b.example");
    let plain = w.open_tab(&win, "c.example");
    w.act(Action::SetPin {
        tab: tile,
        pin: Some(TabPin::TILE),
    });
    w.act(Action::SetPin {
        tab: row,
        pin: Some(TabPin::Row),
    });
    let saved = SavedLayout::of(&w.state, &win, None).expect("saved");
    let before = pins(&w, &win);
    restore(&mut w, &win, saved.clone(), true);
    assert_eq!(pins(&w, &win), before, "the same pins, not copies");
    assert!(!w.state.tabs.contains_key(&plain));
    assert!(
        w.state
            .closed
            .tabs
            .iter()
            .any(|c| c.tab_id.as_ref() == Some(&plain)),
        "a replaced tab can be reopened from recently closed"
    );
    restore(&mut w, &win, saved, false);
    assert_eq!(pins(&w, &win), before);
    assert_eq!(
        w.urls(&win)
            .iter()
            .filter(|u| u.contains("c.example"))
            .count(),
        2,
        "unpinned tabs are added alongside without closing others"
    );
    check_invariants(&w.state);
}

#[test]
fn a_layout_saved_in_one_window_reuses_the_pins_mirrored_into_another() {
    let mut w = World::new();
    let first = w.open();
    let tile = w.open_tab(&first, "a.example");
    w.act(Action::SetPin {
        tab: tile,
        pin: Some(TabPin::TILE),
    });
    w.open_tab(&first, "b.example");
    let second = w.open();
    let mirrored = pins(&w, &second);
    assert_eq!(mirrored.len(), 1, "the pin shows in every window");
    let saved = SavedLayout::of(&w.state, &first, None).expect("saved");
    restore(&mut w, &second, saved, true);
    assert_eq!(pins(&w, &second), mirrored);
    assert_eq!(pins(&w, &first).len(), 1);
    check_invariants(&w.state);
}

#[test]
fn a_pin_in_a_pinned_group_is_reused_only_by_a_grouped_entry() {
    let mut w = World::new();
    let first = w.open();
    let member = w.open_tab(&first, "a.example");
    w.act(Action::SetPin {
        tab: member.clone(),
        pin: Some(TabPin::Row),
    });
    w.act(Action::CreateGroup {
        tabs: vec![member.clone()],
        name: "Pinned".into(),
    });
    let second = w.open();
    let mirrored = pins(&w, &second);
    assert_eq!(mirrored.len(), 1, "the pinned group shows in every window");
    let key = w.state.tabs[&mirrored[0]].pin_key().to_owned();
    let groups_before = w.state.groups.len();
    let made = restore(
        &mut w,
        &second,
        SavedLayout {
            tabs: vec![LayoutTab {
                pin_key: Some(key),
                ..pinned("b.example", LayoutPin::Tile)
            }],
            ..SavedLayout::default()
        },
        false,
    )
    .layout
    .expect("restored");
    check_invariants(&w.state);
    assert!(
        !made.tabs.contains(&mirrored[0]),
        "a grouped pin isn't pulled out of its group to stand in for a tile"
    );
    assert_eq!(w.state.groups.len(), groups_before);
    assert!(w.state.group_of(mirrored[0].as_str()).is_some());
    assert!(w.state.group_of(member.as_str()).is_some());
}

#[test]
fn private_windows_take_plain_tabs_but_no_pins() {
    let mut w = World::new();
    w.open();
    let private = w
        .act(Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile: None,
            url: None,
            frame: None,
        })
        .window
        .expect("a private window");
    let with_pin = SavedLayout {
        tabs: vec![pinned("a.example", LayoutPin::Tile)],
        ..SavedLayout::default()
    };
    let before = w.state.session_json();
    assert!(
        w.try_act(Action::RestoreLayout {
            window: private.clone(),
            layout: Box::new(with_pin),
            close_others: false,
        })
        .is_err()
    );
    assert_eq!(w.state.session_json(), before);
    let made = restore(
        &mut w,
        &private,
        SavedLayout {
            tabs: vec![page("a.example"), page("b.example")],
            ..SavedLayout::default()
        },
        false,
    )
    .layout
    .expect("made")
    .tabs;
    assert!(
        made.iter()
            .all(|t| w.state.tabs[t].profile_id.is_incognito())
    );
    check_invariants(&w.state);
}

#[test]
fn closing_others_leaves_the_window_s_other_profiles_alone() {
    let mut w = World::new();
    let win = w.open();
    let other = w
        .act(Action::CreateProfile {
            name: "Other".into(),
            color: None,
            icon: None,
        })
        .profile
        .expect("a profile");
    let elsewhere = w
        .act(Action::NewTab {
            window: win.clone(),
            tab: NewTab {
                url: Some("https://other.example/".into()),
                profile: Some(other.clone()),
                background: true,
                ..NewTab::default()
            },
        })
        .tab
        .expect("a tab");
    assert_eq!(w.state.tabs[&elsewhere].profile_id, other);
    restore(
        &mut w,
        &win,
        SavedLayout {
            tabs: vec![page("a.example")],
            ..SavedLayout::default()
        },
        true,
    );
    assert!(w.state.tabs.contains_key(&elsewhere));
    check_invariants(&w.state);
}

fn folder_names(w: &World, window: &WindowId) -> Vec<(String, String)> {
    w.order(window)
        .iter()
        .filter_map(|t| match &w.state.tabs[t].pin {
            Some(TabPin::Tile {
                folder: Some(folder),
            }) => Some((folder.id.clone(), folder.name.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn restoring_a_folder_s_old_name_renames_the_whole_folder() {
    let mut w = World::new();
    let win = w.open();
    let mut tile = |w: &mut World, site: &str| {
        let tab = w.open_tab(&win, site);
        w.act(Action::SetPin {
            tab: tab.clone(),
            pin: Some(TabPin::TILE),
        });
        tab
    };
    let tiles = [tile(&mut w, "a.example"), tile(&mut w, "b.example")];
    w.act(Action::AddToTileFolder {
        tabs: vec![tiles[1].clone()],
        onto: tiles[0].clone(),
        before: None,
    });
    let folder = folder_names(&w, &win)[0].0.clone();
    w.act(Action::RenameTileFolder {
        window: win.clone(),
        folder: folder.clone(),
        name: "Work".into(),
    });
    let saved = SavedLayout::of(&w.state, &win, None).expect("saved");
    w.act(Action::RenameTileFolder {
        window: win.clone(),
        folder: folder.clone(),
        name: "Jobs".into(),
    });
    let added_later = tile(&mut w, "c.example");
    w.act(Action::AddToTileFolder {
        tabs: vec![added_later],
        onto: tiles[0].clone(),
        before: None,
    });
    let stamp_before = w
        .state
        .tabs
        .values()
        .find_map(|t| match &t.pin {
            Some(TabPin::Tile { folder: Some(f) }) if f.id == folder => f.renamed_at,
            _ => None,
        })
        .expect("a stamp");
    restore(&mut w, &win, saved, false);
    check_invariants(&w.state);
    let names = folder_names(&w, &win);
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(
        names
            .iter()
            .all(|(id, name)| *id == folder && name == "Work"),
        "every tile of the folder takes the restored name: {names:?}"
    );
    assert!(w.state.tabs.values().all(|t| match &t.pin {
        Some(TabPin::Tile { folder: Some(f) }) if f.id == folder =>
            f.renamed_at > Some(stamp_before),
        _ => true,
    }));
}

#[test]
fn a_restored_pinned_group_keeps_its_identity_in_every_window() {
    let mut w = World::new();
    let first = w.open();
    let member = w.open_tab(&first, "a.example");
    w.act(Action::SetPin {
        tab: member.clone(),
        pin: Some(TabPin::Row),
    });
    w.act(Action::CreateGroup {
        tabs: vec![member.clone()],
        name: "Pinned".into(),
    });
    w.open_tab(&first, "b.example");
    let second = w.open();
    let group_in = |w: &World, window: &WindowId| {
        w.state
            .groups
            .values()
            .find(|g| g.window_id == *window && g.pinned)
            .map(|g| (g.id.clone(), g.pin_key().to_owned()))
            .expect("a pinned group")
    };
    let (first_group, key) = group_in(&w, &first);
    let (second_group, second_key) = group_in(&w, &second);
    assert_eq!(key, second_key, "the mirror shares the key");
    let saved = SavedLayout::of(&w.state, &first, None).expect("saved");
    let made = restore(&mut w, &first, saved, true)
        .layout
        .expect("restored");
    check_invariants(&w.state);
    assert_eq!(made.groups, vec![Some(first_group.clone())]);
    assert_eq!(group_in(&w, &first), (first_group, key.clone()));
    assert_eq!(group_in(&w, &second), (second_group, key));
}
