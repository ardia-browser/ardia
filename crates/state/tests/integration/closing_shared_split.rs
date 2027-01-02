use crate::common::{T0, World, check_invariants, lost_for_good, reloaded};
use state::actions::{Action, PageUpdate, same_address};
use state::ids::{IdGen, TabId, WindowId};
use state::model::{Orientation, TabPin};
use state::splits::{SplitSide, SplitSlot, SplitView};
use state::state::BrowserState;
use state::tabs::Tab;
use std::sync::Arc;

const PAGE: &str = "https://page.example/";
const OTHER: &str = "https://other.example/";
const BESIDE: &str = "https://beside.example/";
const THIRD: &str = "https://third.example/";
const FRONT: &str = "https://front.example/";
const ELSEWHERE: [&str; 6] = [
    PAGE,
    "https://page.example",
    OTHER,
    "https://page.example/#notes",
    "https://page.example/?view=2",
    "about:blank",
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Pair,
    Row,
    Stack,
}

#[derive(Clone, Copy, Debug)]
struct Case {
    shape: Shape,
    at: usize,
    copy: Copy,
    other: &'static str,
    third_window: bool,
    asleep: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Copy {
    Regular,
    PinnedRow,
    TopApp,
    FolderTab,
}

const COPIES: [Copy; 4] = [
    Copy::Regular,
    Copy::PinnedRow,
    Copy::TopApp,
    Copy::FolderTab,
];

fn shared_split(shape: Shape, at: usize, copy: Copy) -> (World, [WindowId; 2], TabId) {
    let mut w = World::new();
    w.set_setting("shareTabsAcrossWindows", true);
    let one = w.open();
    let half = w.open_tab(&one, PAGE);
    match copy {
        Copy::FolderTab => drop(w.act(folder(&half))),
        Copy::PinnedRow => drop(w.set_pin(&half, Some(TabPin::Row))),
        Copy::Regular | Copy::TopApp => drop(w.set_pin(&half, Some(TabPin::TILE))),
    }
    let two = w.open();
    let mut panes = vec![w.open_tab(&one, BESIDE)];
    if shape != Shape::Pair {
        panes.push(w.open_tab(&one, THIRD));
    }
    panes.insert(at, half.clone());
    if shape == Shape::Stack {
        let (tab, side) = match at {
            2 => (panes.remove(1), SplitSide::Top),
            _ => (panes.remove(2), SplitSide::Bottom),
        };
        w.act(split(&panes));
        let anchor = panes[1].clone();
        w.act(Action::DropIntoSplit { tab, anchor, side });
    } else {
        w.act(split(&panes));
    }
    if copy == Copy::Regular {
        let there = copies(&w.state, &two, half.as_str())[0].id.clone();
        w.set_pin(&there, None);
    }
    (w, [one, two], half)
}

fn split(tabs: &[TabId]) -> Action {
    Action::SplitTabs {
        tabs: tabs.to_vec(),
        orientation: Orientation::Horizontal,
    }
}

fn folder(tab: &TabId) -> Action {
    Action::GroupTabs {
        tabs: vec![tab.clone()],
        name: "Docs".into(),
        pinned: true,
    }
}

fn load(tab: &TabId, url: &str) -> Action {
    Action::UpdatePage {
        tab: tab.clone(),
        update: PageUpdate {
            url: Some(url.into()),
            title: Some(url.into()),
            loading: Some(false),
            ..PageUpdate::default()
        },
    }
}

fn pages(s: &BrowserState, tabs: &[TabId]) -> Vec<String> {
    tabs.iter().map(|t| s.tabs[t].url.clone()).collect()
}

fn copies<'a>(s: &'a BrowserState, window: &WindowId, key: &str) -> Vec<&'a Tab> {
    let tabs = s.windows[window].tab_ids.iter().map(|t| &*s.tabs[t]);
    tabs.filter(|t| t.pin_key() == key).collect()
}

fn check_close(before: &BrowserState, closed: &WindowId, after: &BrowserState, why: &str) -> usize {
    let left: Vec<&Tab> = before.windows[closed]
        .tab_ids
        .iter()
        .map(|t| &*before.tabs[t])
        .filter(|t| !t.url.is_empty() && !before.in_pinned_container(t.id.as_str()))
        .filter(|t| !after.tabs.contains_key(t.id.as_str()))
        .collect();
    let entry = after.closed.windows.last();
    let mut on_their_own_page = 0;
    for tab in left {
        let family = |t: &&Arc<Tab>| t.pin_key() == tab.pin_key();
        let copies: Vec<&Arc<Tab>> = after.tabs.values().filter(family).collect();
        let open = copies.iter().any(|t| same_address(&t.url, &tab.url));
        on_their_own_page += usize::from(!open && !copies.is_empty());
        let rows = entry.iter().flat_map(|w| &w.tabs);
        let listed = rows.filter(|t| t.tab_id.as_ref() == Some(&tab.history_key()));
        assert_eq!(listed.count(), usize::from(!open), "{}: {why}", tab.url);
    }
    on_their_own_page
}

fn kept_apart(case: Case) -> bool {
    let (mut w, [one, two], half) = shared_split(case.shape, case.at, case.copy);
    if case.third_window {
        w.open();
    }
    if case.asleep {
        w.open_tab(&one, FRONT);
        let tabs = vec![half.clone()];
        w.act(Action::SleepTabs { tabs });
    }
    let there = copies(&w.state, &two, half.as_str());
    if let Some(tab) = there.first().map(|t| t.id.clone()) {
        w.act(Action::ActivateTab { tab: tab.clone() });
        w.act(load(&tab, case.other));
    }
    let before = w.state.clone();
    let view = before.split_of(half.as_str()).unwrap();
    let panes = pages(&before, &view.tab_ids());
    assert_eq!(
        panes.len(),
        if case.shape == Shape::Pair { 2 } else { 3 },
        "{case:?}"
    );
    assert_eq!(before.tabs[&half].url, PAGE, "{case:?}");
    let close = Action::CloseWindow {
        window: one.clone(),
    };
    w.act(close.clone());
    check_invariants(&w.state);
    assert!(
        lost_for_good(&before, &close, &w.state, w.now).is_empty(),
        "{case:?}"
    );
    let on_their_own_page = check_close(&before, &one, &w.state, &format!("{case:?}"));
    let mut tabs = w.state.tabs.values();
    let open = tabs.any(|t| same_address(&t.url, PAGE));
    if open || before.in_pinned_container(half.as_str()) {
        return false;
    }
    w.state = reloaded(&w.state, w.now + 1);
    let reopen = Action::ReopenClosed { window: None };
    let window = w.act(reopen).window.unwrap();
    check_invariants(&w.state);
    let mut splits = w.state.splits.values().filter(|s| s.window_id == window);
    let restored = splits
        .next()
        .unwrap_or_else(|| panic!("no split: {case:?}"));
    assert_eq!(pages(&w.state, &restored.tab_ids()), panes, "{case:?}");
    let slots = |s: &SplitView| s.slots.iter().map(SplitSlot::is_stack).collect::<Vec<_>>();
    assert_eq!(slots(restored), slots(view), "{case:?}");
    on_their_own_page == 1
}

#[test]
fn a_closed_window_keeps_every_split_page_no_other_window_shows() {
    let places = [(Shape::Pair, 2), (Shape::Row, 3), (Shape::Stack, 3)];
    let places = places.map(|(shape, panes)| (0..panes).map(move |at| (shape, at)));
    let mut kept = 0;
    for (shape, at) in places.into_iter().flatten() {
        for copy in COPIES {
            for other in ELSEWHERE {
                for (third_window, asleep) in
                    [(false, false), (false, true), (true, false), (true, true)]
                {
                    kept += usize::from(kept_apart(Case {
                        shape,
                        at,
                        copy,
                        other,
                        third_window,
                        asleep,
                    }));
                }
            }
        }
    }
    assert_eq!(kept, 128);
}

fn choices(s: &BrowserState, key: &str) -> Vec<Action> {
    let mut actions = Vec::new();
    for (at, window) in s.window_order.iter().enumerate() {
        actions.push(Action::CloseWindow {
            window: window.clone(),
        });
        let Some(copy) = copies(s, window, key).first().copied() else {
            continue;
        };
        let id = &copy.id;
        let own = [PAGE, OTHER][at % 2];
        if copy.page.has_page() && copy.url != own {
            actions.push(load(id, own));
        } else if !copy.page.has_page() {
            actions.push(Action::ActivateTab { tab: id.clone() });
        }
        if copy.page.has_page() {
            let tabs = vec![id.clone()];
            actions.push(Action::SleepTabs { tabs });
        }
        if let Some(view) = s.split_of(id.as_str()) {
            let split = view.id.clone();
            actions.push(Action::Unsplit { split });
        } else {
            let tabs = s.windows[window].tab_ids.iter();
            let beside = tabs.filter(|t| [BESIDE, THIRD].contains(&&*s.tabs[*t].url));
            let mut panes = vec![id.clone()];
            panes.extend(beside.cloned());
            if panes.len() > 1 {
                actions.push(split(&panes[..2]));
            }
            if panes.len() > 2 {
                actions.push(split(&panes[..3]));
            }
        }
        let pin = (!copy.is_pinned()).then_some(TabPin::TILE);
        let tab = id.clone();
        actions.push(Action::SetPin { tab, pin });
        actions.push(Action::CloseTabs {
            tabs: vec![id.clone()],
            last_closes_window: false,
        });
    }
    if let Some(entry) = s.closed.windows.last() {
        actions.push(Action::RestoreClosed {
            id: entry.id.clone(),
            window: None,
        });
    }
    actions
}

fn check_moves(s: &BrowserState, key: &str, now: i64, trace: &[Action]) {
    for from in s.window_order.iter() {
        for to in s.window_order.iter().filter(|w| *w != from) {
            let copies = copies(s, from, key);
            let tabs: Vec<TabId> = copies.iter().take(1).map(|t| t.id.clone()).collect();
            if tabs.is_empty() {
                continue;
            }
            let action = Action::MoveTabs {
                tabs,
                window: to.clone(),
                before: None,
            };
            let mut next = s.clone();
            let ids = IdGen::with_launch("move");
            next.apply(action.clone(), now, &ids)
                .unwrap_or_else(|e| panic!("{trace:?}, {action:?}: {e}"));
            check_invariants(&next);
            let lost = lost_for_good(s, &action, &next, now);
            assert!(lost.is_empty(), "{lost:?} lost by {trace:?}, {action:?}");
        }
    }
}

fn walk(s: &BrowserState, key: &str, trace: &mut Vec<Action>) -> usize {
    check_invariants(s);
    if trace.len() == 6 {
        return 0;
    }
    check_moves(s, key, T0 + 100_000 + trace.len() as i64 * 1000, trace);
    let mut on_their_own_page = 0;
    for action in choices(s, key) {
        let mut next = s.clone();
        let ids = IdGen::with_launch(format!("step{}", trace.len()));
        let now = T0 + 100_000 + trace.len() as i64 * 1000;
        trace.push(action.clone());
        next.apply(action.clone(), now, &ids)
            .unwrap_or_else(|e| panic!("{trace:?}: {e}"));
        let lost = lost_for_good(s, &action, &next, now);
        assert!(lost.is_empty(), "{lost:?} lost by {trace:?}");
        if let Action::CloseWindow { window } = &action {
            on_their_own_page += check_close(s, window, &next, &format!("{trace:?}"));
        }
        on_their_own_page += walk(&next, key, trace);
        trace.pop();
    }
    on_their_own_page
}

#[test]
fn no_order_of_splitting_browsing_and_closing_loses_a_shared_page() {
    for copy in [Copy::Regular, Copy::TopApp] {
        let (w, _, half) = shared_split(Shape::Row, 0, copy);
        let key = w.state.tabs[&half].pin_key().to_owned();
        let on_their_own_page = walk(&w.state, &key, &mut Vec::new());
        assert!(on_their_own_page > 0, "{copy:?}");
    }
}
