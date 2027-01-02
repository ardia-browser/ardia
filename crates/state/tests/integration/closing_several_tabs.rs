use crate::common::{World, check_invariants, counted};
use state::actions::{Action, Outcome};
use state::ids::{TabId, WindowId};
use state::settings::AfterClosingTab;
use std::ops::Range;

const TABS: usize = 5;

fn world(after: AfterClosingTab) -> (World, WindowId, Vec<TabId>) {
    let mut w = World::new();
    w.set_setting("afterClosingTab", after);
    let win = w.open();
    let blank = w.order(&win)[0].clone();
    let tabs: Vec<TabId> = (0..TABS)
        .map(|n| w.open_tab(&win, &format!("https://{n}.example/")))
        .collect();
    w.close(&[&blank]);
    assert_eq!(w.order(&win), tabs);
    (w, win, tabs)
}

fn close(after: AfterClosingTab, shown: usize, closed: &[usize]) -> (usize, Outcome) {
    close_with_folder(after, 0..0, shown, closed)
}

fn close_with_folder(
    after: AfterClosingTab,
    folder: Range<usize>,
    shown: usize,
    closed: &[usize],
) -> (usize, Outcome) {
    let (mut w, win, tabs) = world(after);
    if !folder.is_empty() {
        w.act(Action::GroupTabs {
            tabs: tabs[folder].to_vec(),
            name: "G".into(),
            pinned: false,
        });
        assert_eq!(w.order(&win), tabs);
    }
    w.act(Action::ActivateTab {
        tab: tabs[shown].clone(),
    });
    let closing: Vec<&TabId> = closed.iter().map(|n| &tabs[*n]).collect();
    let outcome = w.close(&closing);
    check_invariants(&w.state);
    let next = w.active(&win);
    let next = tabs.iter().position(|t| *t == next).expect("a listed tab");
    (next, outcome)
}

#[test]
fn tab_below_skips_a_tab_between_the_closed_ones() {
    let (next, outcome) = close(AfterClosingTab::TabBelow, 0, &[0, 2]);
    assert_eq!(next, 3);
    assert_eq!(counted(&outcome.counts, "close_activated_tab_below"), 1);
}

#[test]
fn tab_above_skips_a_tab_between_the_closed_ones() {
    let (next, outcome) = close(AfterClosingTab::TabAbove, 3, &[1, 3]);
    assert_eq!(next, 0);
    assert_eq!(counted(&outcome.counts, "close_activated_tab_above"), 1);
}

#[test]
fn a_tab_between_the_closed_ones_is_a_fallback() {
    let (next, outcome) = close(AfterClosingTab::TabBelow, 2, &[2, 4]);
    assert_eq!(next, 3);
    assert_eq!(counted(&outcome.counts, "close_tab_below_fallbacks"), 1);
    assert_eq!(counted(&outcome.counts, "close_activated_tab_below"), 0);

    let (next, outcome) = close(AfterClosingTab::TabAbove, 2, &[0, 2]);
    assert_eq!(next, 1);
    assert_eq!(counted(&outcome.counts, "close_tab_above_fallbacks"), 1);
    assert_eq!(counted(&outcome.counts, "close_activated_tab_above"), 0);
}

#[test]
fn a_folder_keeps_the_pick_beside_its_own_closed_tab() {
    let (next, outcome) = close_with_folder(AfterClosingTab::TabBelow, 0..3, 0, &[0, 3]);
    assert_eq!(next, 1);
    assert_eq!(counted(&outcome.counts, "close_activated_tab_below"), 1);

    let (next, outcome) = close_with_folder(AfterClosingTab::TabAbove, 2..5, 4, &[1, 4]);
    assert_eq!(next, 3);
    assert_eq!(counted(&outcome.counts, "close_activated_tab_above"), 1);
}

#[test]
fn every_selection_picks_past_its_outermost_closed_tab() {
    let folders = (0..TABS).flat_map(|start| (start..=TABS).map(move |end| start..end));
    for folder in folders {
        for shown in 0..TABS {
            for mask in 1..(1usize << TABS) - 1 {
                if mask & (1 << shown) == 0 {
                    continue;
                }
                let (closed, left): (Vec<usize>, Vec<usize>) =
                    (0..TABS).partition(|n| mask & (1 << n) != 0);
                let stays = folder.contains(&shown) && left.iter().any(|n| folder.contains(n));
                let counts = |n: &&usize| !stays || folder.contains(*n);
                let left: Vec<&usize> = left.iter().filter(counts).collect();
                let edges: Vec<&usize> = closed.iter().filter(counts).collect();
                let (top, bottom) = (edges[0], edges[edges.len() - 1]);
                let below = left.iter().find(|n| **n > bottom).or(left.last());
                let above = left.iter().rfind(|n| **n < top).or(left.first());
                for (after, expected) in [
                    (AfterClosingTab::TabBelow, below),
                    (AfterClosingTab::TabAbove, above),
                ] {
                    assert_eq!(
                        Some(&&close_with_folder(after, folder.clone(), shown, &closed).0),
                        expected,
                        "{after:?}: closing {closed:?} with {shown} shown and {folder:?} in a folder"
                    );
                }
            }
        }
    }
}
