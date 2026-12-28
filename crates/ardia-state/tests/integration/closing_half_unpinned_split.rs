use crate::common::{World, check_invariants};
use ardia_state::actions::Action;
use ardia_state::ids::{TabId, WindowId};
use ardia_state::model::TabPin;
use ardia_state::splits::SplitSide;

const ANCHOR: &str = "https://anchor.example/";
const DOCKED: &str = "https://docked.example/";
const THIRD: &str = "https://third.example/";

struct Docked {
    w: World,
    window: WindowId,
    anchor: TabId,
    docked: TabId,
}

fn dock(w: &mut World, tab: &TabId, anchor: &TabId) {
    w.act(Action::DropIntoSplit {
        tab: tab.clone(),
        anchor: anchor.clone(),
        side: SplitSide::Right,
    });
}

fn docked_onto_a_pin() -> Docked {
    let mut w = World::new();
    let window = w.open();
    let anchor = w.open_tab(&window, ANCHOR);
    w.set_pin(&anchor, Some(TabPin::Row));
    let docked = w.open_tab(&window, DOCKED);
    dock(&mut w, &docked, &anchor);
    Docked {
        w,
        window,
        anchor,
        docked,
    }
}

fn close(w: &mut World, tabs: &[&TabId], last_closes_window: bool) {
    w.act(Action::CloseTabs {
        tabs: tabs.iter().map(|t| (*t).clone()).collect(),
        last_closes_window,
    });
    check_invariants(&w.state);
}

fn closed(w: &World) -> Vec<&str> {
    let mut urls: Vec<&str> = w.state.closed.tabs.iter().map(|c| &*c.tab.url).collect();
    urls.sort_unstable();
    urls
}

fn count(w: &World, url: &str) -> usize {
    w.state.tabs.values().filter(|t| t.url == url).count()
}

#[test]
fn closing_the_docked_half_removes_it_and_reopens_it_once() {
    let mut s = docked_onto_a_pin();
    s.w.set_pin(&s.anchor, None);
    close(&mut s.w, &[&s.docked], false);
    assert!(!s.w.state.tabs.contains_key(&s.docked));
    assert_eq!(closed(&s.w), [DOCKED]);
    assert_eq!(s.w.active(&s.window), s.anchor);
    s.w.act(Action::ReopenClosed { window: None });
    check_invariants(&s.w.state);
    assert_eq!((count(&s.w, ANCHOR), count(&s.w, DOCKED)), (1, 1));
    assert!(closed(&s.w).is_empty());
}

#[test]
fn closing_both_halves_reopens_them_as_one_batch() {
    let mut s = docked_onto_a_pin();
    s.w.set_pin(&s.anchor, None);
    close(&mut s.w, &[&s.anchor, &s.docked], false);
    assert_eq!(closed(&s.w), [ANCHOR, DOCKED]);
    let batches: Vec<_> =
        s.w.state
            .closed
            .tabs
            .iter()
            .map(|c| &c.close_batch)
            .collect();
    assert!(batches[0].is_some());
    assert_eq!(batches[0], batches[1]);
}

#[test]
fn closing_a_sleeping_docked_half_still_lists_it() {
    let mut s = docked_onto_a_pin();
    s.w.set_pin(&s.anchor, None);
    s.w.open_tab(&s.window, "https://front.example/");
    s.w.act(Action::SleepTabs {
        tabs: vec![s.docked.clone()],
    });
    assert!(s.w.state.tabs[&s.docked].is_unloaded());
    close(&mut s.w, &[&s.docked], false);
    assert!(!s.w.state.tabs.contains_key(&s.docked));
    assert_eq!(closed(&s.w), [DOCKED]);
}

#[test]
fn closing_one_docked_pane_leaves_the_others_open() {
    let mut s = docked_onto_a_pin();
    let third = s.w.open_tab(&s.window, THIRD);
    dock(&mut s.w, &third, &s.docked);
    s.w.set_pin(&s.anchor, None);
    close(&mut s.w, &[&s.docked], false);
    assert!(!s.w.state.tabs[&third].is_unloaded());
    assert!(s.w.state.split_of(third.as_str()).is_some());
    assert_eq!(closed(&s.w), [DOCKED]);
    s.w.act(Action::ReopenClosed { window: None });
    check_invariants(&s.w.state);
    assert_eq!((count(&s.w, DOCKED), count(&s.w, THIRD)), (1, 1));
}

#[test]
fn closing_the_last_two_halves_lists_them_only_in_the_window() {
    let mut s = docked_onto_a_pin();
    s.w.set_pin(&s.anchor, None);
    let others: Vec<TabId> = s.w.order(&s.window);
    let others: Vec<&TabId> = others
        .iter()
        .filter(|t| **t != s.anchor && **t != s.docked)
        .collect();
    if !others.is_empty() {
        s.w.close(&others);
    }
    close(&mut s.w, &[&s.anchor, &s.docked], true);
    assert!(!closed(&s.w).contains(&DOCKED));
    let windows = &s.w.state.closed.windows;
    assert_eq!(windows.len(), 1);
    let mut urls: Vec<&str> = windows[0].tabs.iter().map(|t| &*t.snapshot.url).collect();
    urls.sort_unstable();
    assert_eq!(urls, [ANCHOR, DOCKED]);
}

#[test]
fn a_half_from_a_pinned_folder_sleeps_there_when_closed() {
    let mut w = World::new();
    let window = w.open();
    let anchor = w.open_tab(&window, ANCHOR);
    w.set_pin(&anchor, Some(TabPin::Row));
    let docked = w.open_tab(&window, DOCKED);
    let kept = w.open_tab(&window, THIRD);
    w.act(Action::GroupTabs {
        tabs: vec![docked.clone(), kept],
        name: "Docs".into(),
        pinned: true,
    });
    dock(&mut w, &docked, &anchor);
    w.set_pin(&anchor, None);
    close(&mut w, &[&docked], false);
    assert!(w.state.in_pinned_container(docked.as_str()));
    assert!(w.state.tabs[&docked].is_unloaded());
}

#[test]
fn a_half_of_a_pinned_split_sleeps_when_closed() {
    let mut s = docked_onto_a_pin();
    close(&mut s.w, &[&s.docked], false);
    assert!(s.w.state.in_pinned_container(s.docked.as_str()));
    assert!(s.w.state.tabs[&s.docked].is_unloaded());
}
