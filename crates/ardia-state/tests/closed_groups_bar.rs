mod common;

use std::sync::Arc;

use ardia_state::actions::Action;
use ardia_state::windows::WindowKind;
use ardia_state::{EntryId, WindowId};
use common::{World, check_invariants};

fn grouped(w: &mut World, window: &WindowId, name: &str, urls: [&str; 2]) {
    let a = w.open_tab(window, urls[0]);
    let b = w.open_tab(window, urls[1]);
    let group = w
        .act(Action::GroupTabs {
            tabs: vec![a, b],
            name: name.into(),
            pinned: false,
        })
        .group
        .expect("a group");
    w.act(Action::CloseGroup { group });
}

fn bar_groups(w: &World, window: &WindowId) -> Vec<String> {
    let win = w.state.window(window.as_str()).expect("a window");
    let mut names: Vec<String> = w
        .state
        .closed_groups_on_bar(win)
        .iter()
        .map(|group| group.group.name.clone())
        .collect();
    names.sort();
    names
}

fn bar_entry(w: &World, window: &WindowId, name: &str) -> EntryId {
    let win = w.state.window(window.as_str()).expect("a window");
    w.state
        .closed_groups_on_bar(win)
        .into_iter()
        .find(|group| group.group.name == name)
        .map(|group| group.id.clone())
        .expect("a closed group on the bar")
}

#[test]
fn closed_groups_on_the_bar_are_newest_first() {
    let mut w = World::new();
    let win = w.open();
    grouped(&mut w, &win, "Reading", ["a.example", "b.example"]);
    grouped(&mut w, &win, "Shopping", ["c.example", "d.example"]);
    let state_window = w.state.window(win.as_str()).expect("a window");
    let list = w.state.closed_groups_on_bar(state_window);
    assert_eq!(list.len(), 2);
    assert!(
        list.windows(2)
            .all(|pair| pair[0].closed_at >= pair[1].closed_at)
    );
    assert_eq!(bar_groups(&w, &win), vec!["Reading", "Shopping"]);
}

#[test]
fn the_setting_and_the_bookmarks_bar_gate_the_list() {
    let mut w = World::new();
    let win = w.open();
    grouped(&mut w, &win, "Reading", ["a.example", "b.example"]);
    assert_eq!(bar_groups(&w, &win), vec!["Reading"]);

    Arc::make_mut(&mut w.state.settings).show_closed_groups_in_bookmarks_bar = false;
    assert!(bar_groups(&w, &win).is_empty());

    Arc::make_mut(&mut w.state.settings).show_closed_groups_in_bookmarks_bar = true;
    Arc::make_mut(&mut w.state.settings).show_bookmarks = false;
    assert!(bar_groups(&w, &win).is_empty());

    Arc::make_mut(&mut w.state.settings).show_bookmarks = true;
    assert_eq!(bar_groups(&w, &win), vec!["Reading"]);
    check_invariants(&w.state);
}

#[test]
fn a_bar_chip_reopens_its_group_and_other_profiles_stay_off_the_bar() {
    let mut w = World::new();
    let home = w.open();
    grouped(&mut w, &home, "Reading", ["a.example", "b.example"]);
    let work = w
        .act(Action::CreateProfile {
            name: "Work".into(),
            color: None,
            icon: None,
        })
        .profile
        .expect("a profile");
    let other = w
        .act(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(work),
            url: Some("https://start.example/".into()),
            frame: None,
        })
        .window
        .expect("a window");
    grouped(&mut w, &other, "Work stuff", ["c.example", "d.example"]);
    assert_eq!(bar_groups(&w, &home), vec!["Reading"]);
    assert_eq!(bar_groups(&w, &other), vec!["Work stuff"]);

    let entry = bar_entry(&w, &home, "Reading");
    w.act(Action::RestoreClosed {
        id: entry,
        window: Some(home.clone()),
    });
    assert!(bar_groups(&w, &home).is_empty());
    assert!(w.state.groups.values().any(|group| group.name == "Reading"));
    assert_eq!(bar_groups(&w, &other), vec!["Work stuff"]);
    check_invariants(&w.state);
}
