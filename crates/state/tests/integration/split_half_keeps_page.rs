use crate::common::{World, check_invariants, lost_for_good, reloaded};
use state::actions::{Action, same_address};
use state::ids::SplitId;
use state::model::{Orientation, TabPin};
use state::state::BrowserState;
use state::{TabId, WindowId};

const OWN: &str = "https://own.test/";
const AWAY: &str = "https://away.test/";
const OTHER: &str = "https://other.test/";

fn goes_to(w: &mut World, tab: &TabId, url: &str) {
    w.act(Action::ActivateTab { tab: tab.clone() });
    w.report_url(tab, url);
}

fn rows_of(w: &World, window: &WindowId, key: &str) -> Vec<TabId> {
    let mut rows = w.order(window);
    rows.retain(|id| w.state.tabs[id].pin_key() == key);
    rows
}

fn split_in_window_two(w: &mut World, half: &TabId, two: &WindowId, page: Option<&str>) {
    let beside = w.open_tab(two, "https://beside.test/");
    w.act(Action::SplitTabs {
        tabs: vec![half.clone(), beside],
        orientation: Orientation::Horizontal,
    });
    if let Some(page) = page {
        goes_to(w, half, page);
    }
    w.open_tab(two, "https://front.test/");
}

#[test]
fn closing_a_shared_tab_leaves_the_page_of_a_split_half_alone() {
    for page in [None, Some(OWN), Some(AWAY)] {
        for unpinned_first in [false, true] {
            for close_beside_the_split in [true, false] {
                let case = format!(
                    "opened on {page:?}, unpinned first: {unpinned_first}, here: {close_beside_the_split}"
                );
                let mut w = World::new();
                w.set_setting("shareTabsAcrossWindows", true);
                let one = w.open();
                let tab = w.open_tab(&one, OWN);
                w.set_pin(&tab, Some(TabPin::TILE));
                let two = w.open();
                let half = rows_of(&w, &two, tab.as_str()).remove(0);
                split_in_window_two(&mut w, &half, &two, page);
                if unpinned_first {
                    w.set_pin(&half, None);
                    goes_to(&mut w, &tab, OTHER);
                } else {
                    goes_to(&mut w, &tab, OTHER);
                    w.set_pin(&half, None);
                }
                w.act(Action::SleepTabs {
                    tabs: vec![half.clone()],
                });
                let shown = page.unwrap_or(OWN);
                assert_eq!(w.state.tabs[&half].url, shown, "{case}");
                assert!(w.state.split_of(half.as_str()).is_some(), "{case}");
                let row = w
                    .order(&two)
                    .into_iter()
                    .find(|id| w.state.tabs[id].url == OTHER)
                    .unwrap_or_else(|| panic!("window two lists the shared tab: {case}"));

                w.act(Action::CloseTabs {
                    tabs: vec![if close_beside_the_split { row } else { tab }],
                    last_closes_window: false,
                });
                check_invariants(&w.state);
                let kept = w.state.tabs.get(&half).map(|t| t.url.as_str());
                assert_eq!(kept, Some(shown), "{case}");
                assert!(w.state.split_of(half.as_str()).is_some(), "{case}");
                assert!(w.state.tabs.values().all(|t| t.url != OTHER), "{case}");
                assert!(w.state.closed.snapshots().any(|t| t.url == OTHER), "{case}");
            }
        }
    }
}

#[test]
fn a_split_half_keeps_its_page_when_its_tab_was_unpinned_in_a_window_that_never_opened_it() {
    for page in [OWN, AWAY] {
        let mut w = World::new();
        w.set_setting("shareTabsAcrossWindows", true);
        let two = w.open();
        let half = w.open_tab(&two, OWN);
        w.set_pin(&half, Some(TabPin::TILE));
        let one = w.open();
        let elsewhere = rows_of(&w, &one, half.as_str()).remove(0);
        split_in_window_two(&mut w, &half, &two, Some(page));
        w.set_pin(&elsewhere, None);
        w.act(Action::SleepTabs {
            tabs: vec![half.clone()],
        });
        goes_to(&mut w, &elsewhere, OTHER);
        let row = w
            .order(&two)
            .into_iter()
            .find(|id| w.state.tabs[id].url == OTHER)
            .unwrap_or_else(|| panic!("window two lists the shared tab: {page}"));
        assert_eq!(w.state.tabs[&half].url, page);

        w.act(Action::CloseTabs {
            tabs: vec![row],
            last_closes_window: false,
        });
        check_invariants(&w.state);
        let kept = w.state.tabs.get(&half).map(|t| t.url.as_str());
        assert_eq!(kept, Some(page));
        assert!(w.state.split_of(half.as_str()).is_some(), "{page}");
        assert!(w.state.closed.snapshots().any(|t| t.url == OTHER), "{page}");
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Exit,
    TakeOutThisHalf,
    TakeOutTheOther,
    CloseTheOther,
    TearOffThisHalf,
    TearOffTheOther,
    MoveThisHalf,
    MoveTheOther,
    ReplaceThisHalf,
    DragIntoThePins,
    DragIntoThePinsWithItsRow,
    PinBoth,
    PinThisHalf,
    PinAsFolder,
}

const ENDS: [End; 14] = [
    End::Exit,
    End::TakeOutThisHalf,
    End::TakeOutTheOther,
    End::CloseTheOther,
    End::TearOffThisHalf,
    End::TearOffTheOther,
    End::MoveThisHalf,
    End::MoveTheOther,
    End::ReplaceThisHalf,
    End::DragIntoThePins,
    End::DragIntoThePinsWithItsRow,
    End::PinBoth,
    End::PinThisHalf,
    End::PinAsFolder,
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    NeverOpened,
    Opened,
    OpenedBesideTheSplit,
}

const ROWS: [Row; 3] = [Row::NeverOpened, Row::Opened, Row::OpenedBesideTheSplit];

fn end_of(
    end: End,
    split: SplitId,
    [half, beside]: [TabId; 2],
    [front, row]: [TabId; 2],
    other: &WindowId,
) -> Action {
    let both = vec![half.clone(), beside.clone()];
    match end {
        End::Exit => Action::Unsplit { split },
        End::TakeOutThisHalf => Action::RemoveFromSplit { tab: half },
        End::TakeOutTheOther => Action::RemoveFromSplit { tab: beside },
        End::CloseTheOther => Action::CloseTabs {
            tabs: vec![beside],
            last_closes_window: false,
        },
        End::TearOffThisHalf => Action::TearOffTabs {
            tabs: vec![half],
            frame: None,
        },
        End::TearOffTheOther => Action::TearOffTabs {
            tabs: vec![beside],
            frame: None,
        },
        End::MoveThisHalf => Action::MoveTabs {
            tabs: vec![half],
            window: other.clone(),
            before: None,
        },
        End::MoveTheOther => Action::MoveTabs {
            tabs: vec![beside],
            window: other.clone(),
            before: None,
        },
        End::ReplaceThisHalf => Action::ReplaceSplitPane {
            pane: half,
            tab: front,
        },
        End::DragIntoThePins => Action::DropPinnedRows {
            tabs: both,
            before: None,
        },
        End::DragIntoThePinsWithItsRow => Action::DropPinnedRows {
            tabs: vec![half, row],
            before: None,
        },
        End::PinBoth => Action::PinTabs {
            tabs: both,
            pin: Some(TabPin::Row),
        },
        End::PinThisHalf => Action::SetPin {
            tab: half,
            pin: Some(TabPin::Row),
        },
        End::PinAsFolder => Action::GroupTabs {
            tabs: both,
            name: "Docs".into(),
            pinned: true,
        },
    }
}

#[test]
fn a_split_that_ends_keeps_its_page_and_the_one_its_tab_shows_in_the_list() {
    let listed = |w: &World, window: &WindowId, page: &str| {
        let order = w.order(window).into_iter();
        let rows = order.filter(|id| w.state.split_of(id.as_str()).is_none());
        rows.filter(|id| w.state.tabs[id].url == page)
            .collect::<Vec<_>>()
    };
    let mut wrong = Vec::new();
    for end in ENDS {
        for row in ROWS {
            for asleep in [false, true] {
                let case = format!("{end:?}, {row:?}, split asleep: {asleep}");
                let mut w = World::new();
                w.set_setting("shareTabsAcrossWindows", true);
                let two = w.open();
                let half = w.open_tab(&two, OWN);
                w.set_pin(&half, Some(TabPin::TILE));
                let one = w.open();
                let elsewhere = rows_of(&w, &one, half.as_str()).remove(0);
                split_in_window_two(&mut w, &half, &two, Some(AWAY));
                w.set_pin(&elsewhere, None);
                if asleep {
                    let tabs = vec![half.clone()];
                    w.act(Action::SleepTabs { tabs });
                }
                let opened_in = match row {
                    Row::NeverOpened => None,
                    Row::Opened => Some(&one),
                    Row::OpenedBesideTheSplit => Some(&two),
                };
                if let Some(window) = opened_in {
                    let tab = listed(&w, window, OWN).remove(0);
                    w.act(Action::ActivateTab { tab });
                    let tab = w.active(window);
                    goes_to(&mut w, &tab, OTHER);
                }
                let own = if opened_in.is_some() { OTHER } else { OWN };
                let split = w.state.split_of(half.as_str()).cloned().expect(&case);
                assert_eq!(w.state.tabs[&half].url, AWAY, "{case}");
                for window in [&one, &two] {
                    assert_eq!(listed(&w, window, own).len(), 1, "{case}: {window}");
                }
                let mut panes = split.tab_ids().into_iter();
                let beside = panes.find(|id| *id != half).expect("the other half");
                let rest =
                    ["https://front.test/", own].map(|page| listed(&w, &two, page).remove(0));

                let ended = w.act(end_of(end, split.id.clone(), [half, beside], rest, &one));
                if end == End::TearOffThisHalf {
                    let window = ended.window.expect("a window of its own");
                    assert_eq!(w.active_url(&window), AWAY, "{case}");
                }
                check_invariants(&w.state);
                for page in [AWAY, own] {
                    let times = [&one, &two].map(|window| {
                        let order = w.order(window);
                        let shown = order.iter().filter(|id| w.state.tabs[*id].url == page);
                        shown.count()
                    });
                    let closed = end == End::ReplaceThisHalf && page == AWAY;
                    let kept = if closed {
                        w.state.closed.snapshots().any(|t| t.url == page)
                    } else {
                        times == [1, 1]
                    };
                    if !kept {
                        wrong.push(format!("{case}: {page} is listed {times:?} times"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const TILE: &str = "https://tile.test/";

fn group(tab: &TabId, name: &str, pinned: bool) -> Action {
    Action::GroupTabs {
        tabs: vec![tab.clone()],
        name: name.into(),
        pinned,
    }
}

fn after_split(other: &str, third: bool, in_folder: bool) -> (World, TabId, TabId) {
    let mut w = World::new();
    w.set_setting("shareTabsAcrossWindows", true);
    let one = w.open();
    let filed = w.open_tab(&one, "https://filed.test/");
    w.act(group(&filed, "Pinned", true));
    let tile = w.open_tab(&one, TILE);
    w.set_pin(&tile, Some(TabPin::TILE));
    let tab = w.open_tab(&one, OWN);
    w.set_pin(&tab, Some(TabPin::TILE));
    let two = w.open();
    let copy = rows_of(&w, &two, tab.as_str()).remove(0);
    if third {
        w.open();
    }
    let beside = w.open_tab(&one, OTHER);
    w.act(Action::SplitTabs {
        tabs: vec![tab.clone(), beside],
        orientation: Orientation::Horizontal,
    });
    w.set_pin(&copy, None);
    w.act(Action::ActivateTab { tab: copy.clone() });
    let split = w.state.split_of(tab.as_str()).unwrap().id.clone();
    w.act(Action::Unsplit { split });
    if in_folder {
        w.act(group(&copy, "Open", false));
    }
    w.act(Action::SleepTabs {
        tabs: vec![tab.clone()],
    });
    w.report_url(&copy, other);

    assert_eq!(w.state.tabs[&tab].url, OWN);
    assert_eq!(w.state.tabs[&copy].url, other);
    assert_eq!(w.state.tabs[&tab].pin_key(), w.state.tabs[&copy].pin_key());
    (w, tab, copy)
}

fn ways_to_pin(s: &BrowserState, id: &TabId) -> Vec<Action> {
    let tab = id.clone();
    let tabs = vec![id.clone()];
    let window = &s.tabs[id].window_id;
    let mut here = s.groups.values().filter(|g| g.window_id == *window);
    let folder = here.find(|g| g.pinned).unwrap().id.clone();
    let mut order = s.windows[window].tab_ids.iter();
    let onto = order.find(|t| s.tabs[*t].url == TILE).unwrap().clone();
    let mut ways = vec![
        Action::SetPin {
            tab: tab.clone(),
            pin: Some(TabPin::TILE),
        },
        Action::PinTabs {
            tabs: tabs.clone(),
            pin: Some(TabPin::Row),
        },
        Action::DropPinnedRows {
            tabs: tabs.clone(),
            before: None,
        },
        Action::AddToGroup {
            group: folder.clone(),
            tabs: tabs.clone(),
        },
        Action::MoveIntoFolder {
            tab,
            group: folder,
            before: None,
        },
        Action::AddToTileFolder {
            tabs,
            onto,
            before: None,
        },
    ];
    ways.push(match s.group_of(id.as_str()) {
        None => group(id, "Docs", true),
        Some(open) => Action::MoveGroup {
            group: open.id.clone(),
            before: None,
            pinned: true,
            parent: None,
        },
    });
    ways
}

fn check_repin(w: &mut World, action: &Action, id: &TabId, displaced: &TabId, case: &str) {
    let before = w.state.clone();
    let kept = &before.tabs[id].url;
    let left = &before.tabs[displaced];
    w.act(action.clone());
    check_invariants(&w.state);
    assert_eq!(&w.state.tabs[id].url, kept, "{case}");
    let lost = lost_for_good(&before, action, &w.state, w.now);
    assert!(lost.is_empty(), "{lost:?} lost by {case}");
    if same_address(kept, &left.url) {
        assert!(w.state.closed.tabs.is_empty(), "{case}");
        return;
    }
    assert_eq!(w.state.closed.tabs.len(), 1, "{case}");
    let entry = &w.state.closed.tabs[0];
    assert_eq!(entry.tab.url, left.url, "{case}");
    assert_eq!(entry.tab_id.as_ref(), Some(displaced), "{case}");
    let restore = Action::RestoreClosed {
        id: entry.id.clone(),
        window: None,
    };
    w.state = reloaded(&w.state, w.now);
    w.act(restore);
    check_invariants(&w.state);
    assert_eq!(&w.state.tabs[id].url, kept, "{case}");
    assert!(w.state.in_pinned_container(id.as_str()), "{case}");
    let back = w.state.active_tab(left.window_id.as_str()).expect(case);
    assert_eq!(back.url, left.url, "{case}");
    assert_eq!(back.history_key(), left.history_key(), "{case}");
    assert!(!w.state.in_pinned_container(back.id.as_str()), "{case}");
}

const PAGES: [&str; 6] = [
    AWAY,
    OTHER,
    OWN,
    "https://own.test",
    "https://own.test/#notes",
    "https://own.test/?q=2",
];

#[test]
fn repinning_after_a_split_keeps_both_pages() {
    let mut checked = 0;
    for other in PAGES {
        for (third, in_folder) in [(false, false), (false, true), (true, false), (true, true)] {
            let (mut w, tab, copy) = after_split(other, third, in_folder);
            let before = w.state.clone();
            for (id, displaced) in [(&tab, &copy), (&copy, &tab)] {
                for action in ways_to_pin(&before, id) {
                    let case = format!("{action:?}, {other}, third: {third}, folder: {in_folder}");
                    w.state = before.clone();
                    check_repin(&mut w, &action, id, displaced, &case);
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 336);
}

fn ways_to_close(s: &BrowserState, id: &TabId) -> Vec<Action> {
    let tabs = vec![id.clone()];
    let mut ways = vec![
        Action::CloseTabs {
            tabs: tabs.clone(),
            last_closes_window: false,
        },
        Action::CloseTabs {
            tabs: tabs.clone(),
            last_closes_window: true,
        },
        Action::CleanUpTabs { tabs },
        Action::ClearUnpinned {
            window: s.tabs[id].window_id.clone(),
        },
    ];
    if let Some(g) = s.group_of(id.as_str()) {
        ways.push(Action::CloseGroup {
            group: g.id.clone(),
        });
        ways.push(Action::DeleteGroup {
            group: g.id.clone(),
        });
    }
    ways
}

fn check_shared_close(w: &mut World, action: &Action, id: &TabId, displaced: &TabId, case: &str) {
    let before = w.state.clone();
    let asked = &before.tabs[id];
    let left = &before.tabs[displaced];
    w.act(action.clone());
    check_invariants(&w.state);
    let lost = lost_for_good(&before, action, &w.state, w.now);
    assert!(lost.is_empty(), "{lost:?} lost by {case}");
    let closed = &w.state.closed;
    if w.state.tabs.contains_key(id) {
        assert!(
            matches!(
                action,
                Action::CleanUpTabs { .. } | Action::ClearUnpinned { .. }
            ),
            "{case}"
        );
        assert!(w.state.tabs.contains_key(displaced), "{case}");
        assert!(closed.tabs.is_empty(), "{case}");
        return;
    }
    let separate = !same_address(&asked.url, &left.url);
    let entry = match action {
        Action::CloseGroup { .. } => &closed.groups.last().unwrap().tabs[0],
        Action::DeleteGroup { .. } => &closed.deleted_groups.last().unwrap().tabs[0],
        Action::CleanUpTabs { .. } => &closed.all_cleaned().next().unwrap().tab,
        _ => &closed.tabs.last().unwrap().tab,
    };
    assert_eq!(entry.url, asked.url, "{case}");
    let count = closed.tabs.len()
        + closed.all_cleaned().count()
        + closed.groups.len()
        + closed.deleted_groups.len();
    assert_eq!(count, 1 + usize::from(separate), "{case}");
    if !separate {
        return;
    }
    let extra = &closed.tabs[0];
    assert_eq!(extra.tab.url, left.url, "{case}");
    assert_eq!(extra.tab_id.as_ref(), Some(displaced), "{case}");
    let restore = Action::RestoreClosed {
        id: extra.id.clone(),
        window: None,
    };
    w.state = reloaded(&w.state, w.now);
    w.act(restore);
    check_invariants(&w.state);
    let back = w.state.active_tab(left.window_id.as_str()).expect(case);
    assert_eq!(back.url, left.url, "{case}");
    assert_eq!(back.history_key(), left.history_key(), "{case}");
    assert!(!w.state.in_pinned_container(back.id.as_str()), "{case}");
}

#[test]
fn closing_after_a_split_keeps_both_pages() {
    let mut checked = 0;
    for other in PAGES {
        for (third, in_folder) in [(false, false), (false, true), (true, false), (true, true)] {
            let (mut w, tab, copy) = after_split(other, third, in_folder);
            let before = w.state.clone();
            for (id, displaced) in [(&tab, &copy), (&copy, &tab)] {
                for action in ways_to_close(&before, id) {
                    w.state = before.clone();
                    let case = format!("{action:?}, {other}, third: {third}, folder: {in_folder}");
                    check_shared_close(&mut w, &action, id, displaced, &case);
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 240);
}

#[test]
fn forgetting_or_removing_elsewhere_never_lists_the_other_copy() {
    for (third, in_folder) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut w, tab, copy) = after_split(AWAY, third, in_folder);
        let before = w.state.clone();
        for id in [tab, copy] {
            let tabs = vec![id.clone()];
            for action in [
                Action::ForgetTabs { tabs: tabs.clone() },
                Action::CloseSyncedTabs { tabs: tabs.clone() },
                Action::CloseTabsClosedElsewhere { tabs },
            ] {
                w.state = before.clone();
                w.act(action.clone());
                check_invariants(&w.state);
                let closed = &w.state.closed;
                if matches!(action, Action::ForgetTabs { .. }) {
                    assert!(closed.tabs.is_empty());
                } else {
                    assert_eq!(closed.tabs.len(), 1);
                    assert_eq!(closed.tabs[0].tab_id.as_ref(), Some(&id));
                }
                assert!(closed.groups.is_empty() && closed.all_cleaned().next().is_none());
            }
        }
    }
}

#[test]
fn reopen_after_a_shared_close_brings_back_the_requested_page_first() {
    for live in [false, true] {
        let (mut w, tab, copy) = after_split(AWAY, true, true);
        let (first, second) = if live { (copy, tab) } else { (tab, copy) };
        let before = w.state.clone();
        w.close(&[&first]);
        w.state = reloaded(&w.state, w.now);
        for id in [first, second] {
            let was = &before.tabs[&id];
            w.act(Action::ReopenClosed { window: None });
            check_invariants(&w.state);
            let back = w.state.active_tab(was.window_id.as_str()).unwrap();
            assert_eq!(back.url, was.url);
            assert_eq!(back.history_key(), was.history_key());
        }
        assert!(w.state.closed.tabs.is_empty());
        for url in [AWAY, OWN] {
            assert!(w.state.tabs.values().any(|t| t.url == url));
        }
    }
}

#[test]
fn closing_shared_tabs_together_only_adds_the_missing_page() {
    for third in [false, true] {
        let (mut w, tab, copy) = after_split(AWAY, third, false);
        let one = w.state.tabs[&tab].window_id.clone();
        let other = w
            .order(&one)
            .into_iter()
            .find(|t| w.state.tabs[t].url == OTHER)
            .unwrap();
        let before = w.state.clone();
        w.close(&[&tab, &other]);
        check_invariants(&w.state);
        let entries = &w.state.closed.tabs;
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].tab_id.as_ref(), Some(&copy));
        assert!(entries[1].close_batch.is_some());
        assert_eq!(entries[1].close_batch, entries[2].close_batch);
        let store =
            state::store::BrowserStore::in_memory(before, state::ids::IdGen::with_launch("mixed"));
        store
            .dispatch_batch(vec![
                Action::CloseTabs {
                    tabs: vec![tab],
                    last_closes_window: false,
                },
                Action::CloseTabsClosedElsewhere { tabs: vec![other] },
            ])
            .unwrap();
        let after = store.snapshot();
        check_invariants(&after);
        let mut urls: Vec<_> = after
            .closed
            .tabs
            .iter()
            .map(|c| c.tab.url.as_str())
            .collect();
        urls.sort();
        assert_eq!(urls, [AWAY, OTHER, OWN]);
    }
}

#[test]
fn clearing_recently_closed_in_a_batch_only_clears_earlier_closes() {
    for in_folder in [false, true] {
        let (mut w, tab, copy) = after_split(AWAY, true, in_folder);
        let window = w.state.tabs[&copy].window_id.clone();
        let clear = Action::ClearRecentlyClosed {
            window: Some(window.clone()),
        };
        let switch = Action::SwitchProfile {
            window,
            profile: w.create_profile("Work"),
        };
        assert_eq!(w.state.tabs[&tab].url, OWN);
        assert_eq!(w.state.tabs[&copy].url, AWAY);
        let close = if in_folder {
            Action::CloseGroup {
                group: w.state.group_of(tab.as_str()).unwrap().id.clone(),
            }
        } else {
            Action::CloseTabs {
                tabs: vec![tab],
                last_closes_window: false,
            }
        };
        for (actions, expected) in [
            (vec![close.clone(), clear.clone()], 0),
            (vec![clear.clone(), close.clone()], 2),
            (vec![close, switch, clear], 2),
        ] {
            let store = state::store::BrowserStore::in_memory(
                w.state.clone(),
                state::ids::IdGen::with_launch("clear"),
            );
            store.dispatch_batch(actions).unwrap();
            let after = store.snapshot();
            check_invariants(&after);
            let count = after.closed.tabs.len() + after.closed.groups.len();
            assert_eq!(count, expected);
        }
    }
}
