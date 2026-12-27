use crate::common::{World, check_invariants, lost_for_good, reloaded};
use ardia_state::actions::{Action, PageUpdate};
use ardia_state::ids::{SplitId, TabId, WindowId};
use ardia_state::model::TabPin;
use ardia_state::splits::SplitSide;

const HOME: &str = "https://home.example/";
const NEXT: &str = "https://home.example/next";
const LATER: &str = "https://home.example/later";
const AWAY: &str = "https://away.example/";
const BESIDE: &str = "https://beside.example/";
const FRONT: &str = "https://front.example/";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pinned {
    Row,
    TopApp,
    Folder,
}

const PINNED: [Pinned; 3] = [Pinned::Row, Pinned::TopApp, Pinned::Folder];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pane {
    AtHome,
    Away,
    HomeAsleep,
    AwayAsleep,
}

const PANES: [Pane; 4] = [Pane::AtHome, Pane::Away, Pane::HomeAsleep, Pane::AwayAsleep];

#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Close,
    CloseInFront,
    CloseOthers,
    CloseElsewhere,
    CloseSynced,
    Unsplit,
    TakeOut,
    TakeOther,
    TearOff,
}

const ENDS: [End; 9] = [
    End::Close,
    End::CloseInFront,
    End::CloseOthers,
    End::CloseElsewhere,
    End::CloseSynced,
    End::Unsplit,
    End::TakeOut,
    End::TakeOther,
    End::TearOff,
];

fn go_to(w: &mut World, tab: &TabId, url: &str) {
    let update = PageUpdate {
        url: Some(url.into()),
        loading: Some(false),
        ..PageUpdate::default()
    };
    let tab = tab.clone();
    w.act(Action::UpdatePage { tab, update });
}

fn show(w: &mut World, tab: &TabId) {
    w.act(Action::ActivateTab { tab: tab.clone() });
    let shown = &w.state.tabs[tab];
    if !shown.page.has_page() {
        let url = shown.url.clone();
        go_to(w, tab, &url);
    }
}

fn pin(w: &mut World, tab: &TabId, how: Pinned) {
    match how {
        Pinned::Row => {
            w.set_pin(tab, Some(TabPin::Row));
        }
        Pinned::TopApp => {
            w.set_pin(tab, Some(TabPin::TILE));
        }
        Pinned::Folder => {
            let tabs = vec![tab.clone()];
            if w.state.group_of(tab.as_str()).is_some() {
                w.act(Action::RemoveFromGroups { tabs: tabs.clone() });
            }
            w.act(Action::GroupTabs {
                tabs,
                name: "Docs".into(),
                pinned: true,
            });
        }
    }
    assert!(w.state.in_pinned_container(tab.as_str()), "{how:?}");
}

fn is_open(w: &World, url: &str) -> bool {
    w.state.tabs.values().any(|t| t.url == url)
}

fn listed(w: &World) -> Vec<&str> {
    let closed = w.state.closed.tabs.iter();
    closed.map(|c| c.tab.url.as_str()).collect()
}

fn act_and_lose_nothing(w: &mut World, action: Action, why: &str) {
    let before = w.state.clone();
    w.act(action.clone());
    check_invariants(&w.state);
    let lost = lost_for_good(&before, &action, &w.state, w.now);
    assert!(lost.is_empty(), "{why}: lost {lost:?}");
}

struct Split {
    w: World,
    two: WindowId,
    again: TabId,
    pane: TabId,
    beside: TabId,
    front: TabId,
    split: SplitId,
}

impl Split {
    fn with_pane_pinned_again(first: Pinned, again: Pinned, pane_page: Pane) -> Self {
        let mut w = World::new();
        let one = w.open();
        let pinned = w.open_tab(&one, HOME);
        pin(&mut w, &pinned, first);
        let two = w.open();
        let beside = w.open_tab(&two, BESIDE);
        let front = w.open_tab(&two, FRONT);
        w.open_tab(&one, FRONT);
        w.act(Action::SleepTabs {
            tabs: vec![pinned.clone()],
        });
        let copy = |w: &World, window: &WindowId| {
            let mut tabs = w.order(window).into_iter();
            let copy = tabs.find(|t| w.state.tabs[t].pin_key() == pinned.as_str());
            copy.expect("both windows list the pin")
        };
        for window in [&two, &one, &two] {
            w.act(Action::FocusWindow {
                window: window.clone(),
            });
            let tab = copy(&w, window);
            show(&mut w, &tab);
            let shown = w.active(window);
            show(&mut w, &shown);
        }
        let pane = w.active(&two);
        assert_ne!(pane, pinned, "the pane is the copy");
        w.act(Action::DropIntoSplit {
            tab: pane.clone(),
            anchor: beside.clone(),
            side: SplitSide::Right,
        });
        assert!(!w.state.in_pinned_container(pane.as_str()));
        show(&mut w, &pinned);
        go_to(&mut w, &pinned, NEXT);
        pin(&mut w, &pinned, again);
        w.act(Action::FocusWindow {
            window: two.clone(),
        });
        show(&mut w, &beside);
        show(&mut w, &pane);
        if matches!(pane_page, Pane::Away | Pane::AwayAsleep) {
            go_to(&mut w, &pane, AWAY);
        }
        if matches!(pane_page, Pane::HomeAsleep | Pane::AwayAsleep) {
            show(&mut w, &front);
            w.act(Action::SleepTabs {
                tabs: vec![pane.clone(), beside.clone()],
            });
        }
        let split = w.state.split_of(pane.as_str()).expect("a split").id.clone();
        Self {
            w,
            two,
            again: pinned,
            pane,
            beside,
            front,
            split,
        }
    }

    fn page(&self) -> String {
        self.w.state.tabs[&self.pane].url.clone()
    }

    fn end(&mut self, how: End, why: &str) {
        if how == End::CloseInFront {
            let tab = self.beside.clone();
            self.w.act(Action::ActivateTab { tab });
        }
        let beside = self.beside.clone();
        let close = |tabs| Action::CloseTabs {
            tabs,
            last_closes_window: false,
        };
        let action = match how {
            End::Close | End::CloseInFront => close(vec![beside]),
            End::CloseOthers => close(vec![beside, self.front.clone()]),
            End::CloseElsewhere => Action::CloseTabsClosedElsewhere { tabs: vec![beside] },
            End::CloseSynced => Action::CloseSyncedTabs { tabs: vec![beside] },
            End::Unsplit => Action::Unsplit {
                split: self.split.clone(),
            },
            End::TakeOut => Action::RemoveFromSplit {
                tab: self.pane.clone(),
            },
            End::TakeOther => Action::RemoveFromSplit { tab: beside },
            End::TearOff => Action::TearOffTabs {
                tabs: vec![beside],
                frame: None,
            },
        };
        act_and_lose_nothing(&mut self.w, action, why);
    }
}

fn every_case(mut check: impl FnMut(Split, End, &str)) {
    for first in [Pinned::Row, Pinned::Folder] {
        for again in PINNED {
            for pane in PANES {
                for end in ENDS {
                    let why = format!("{first:?}, again as {again:?}, {pane:?}, {end:?}");
                    let split = Split::with_pane_pinned_again(first, again, pane);
                    check(split, end, &why);
                }
            }
        }
    }
}

#[test]
fn a_pane_stays_open_as_a_regular_tab_when_its_pin_was_pinned_again() {
    every_case(|mut s, end, why| {
        let page = s.page();
        let pinned = |s: &Split| {
            let tabs = s.w.state.tabs.values();
            let pins = tabs.filter(|t| s.w.state.in_pinned_container(t.id.as_str()));
            let pins = pins.map(|t| (t.window_id.clone(), t.pin_key().to_owned(), t.url.clone()));
            pins.collect::<std::collections::BTreeSet<_>>()
        };
        let pins = pinned(&s);
        s.end(end, why);
        let pane = s.w.state.tabs.get(&s.pane);
        let pane = pane.unwrap_or_else(|| panic!("{why}: the pane is gone"));
        assert_eq!((&pane.url, &pane.window_id), (&page, &s.two), "{why}");
        assert_eq!((&pane.pin, &pane.pinned_url), (&None, &None), "{why}");
        assert!(!s.w.state.in_pinned_container(s.pane.as_str()), "{why}");
        assert!(!listed(&s.w).contains(&page.as_str()), "{why}");
        let gone: Vec<_> = pins.difference(&pinned(&s)).cloned().collect();
        assert!(gone.is_empty(), "{why}: {gone:?}");
        let open = s.w.state.tabs.values().filter(|t| t.url == page);
        assert_eq!(open.count(), 1, "{why}");
        check_invariants(&reloaded(&s.w.state, s.w.now));
    });
}

#[test]
fn a_blank_pane_goes_back_into_its_pin() {
    for again in PINNED {
        let mut s = Split::with_pane_pinned_again(Pinned::Row, again, Pane::AtHome);
        go_to(&mut s.w, &s.pane.clone(), "about:blank");
        let why = format!("again as {again:?}");
        s.end(End::Close, &why);
        let blank = |t: &std::sync::Arc<ardia_state::tabs::Tab>| {
            t.url == "about:blank" && !s.w.state.in_pinned_container(t.id.as_str())
        };
        assert!(!s.w.state.tabs.values().any(blank), "{why}: an empty tab stays");
        assert!(is_open(&s.w, NEXT), "{why}");
    }
}

#[test]
fn a_pane_on_the_same_page_as_its_pin_goes_back_into_it() {
    for first in [Pinned::Row, Pinned::Folder] {
        for again in PINNED {
            for end in ENDS {
                let why = format!("{first:?}, again as {again:?}, {end:?}");
                let mut s = Split::with_pane_pinned_again(first, again, Pane::AtHome);
                go_to(&mut s.w, &s.pane.clone(), NEXT);
                s.end(end, &why);
                let regular = s.w.state.tabs.values().filter(|t| t.url == NEXT);
                let regular = regular.filter(|t| !s.w.state.in_pinned_container(t.id.as_str()));
                assert_eq!(regular.count(), 0, "{why}: the page is doubled");
                assert!(is_open(&s.w, NEXT), "{why}");
            }
        }
    }
}

#[test]
fn the_page_of_the_tab_pinned_again_stays_within_reach() {
    for moved_on in [false, true] {
        every_case(|mut s, end, why| {
            let why = format!("{why}, moved on: {moved_on}");
            if moved_on {
                go_to(&mut s.w, &s.again.clone(), LATER);
            }
            s.end(end, &why);
            let mut homes = s.w.state.tabs.values().map(|t| t.pinned_url.as_deref());
            let page = if moved_on { LATER } else { NEXT };
            let leads_there = !moved_on && homes.any(|home| home == Some(NEXT));
            assert!(
                leads_there || is_open(&s.w, page) || listed(&s.w).contains(&page),
                "{why}"
            );
        });
    }
}

#[test]
fn a_pane_goes_back_to_its_pin_without_an_entry_when_nothing_else_was_pinned_there() {
    for first in [Pinned::Row, Pinned::Folder] {
        for end in ENDS {
            let why = format!("{first:?}, {end:?}");
            let mut s = Split::with_pane_pinned_again(first, Pinned::Row, Pane::AtHome);
            s.w.set_pin(&s.again.clone(), None);
            s.end(end, &why);
            assert!(s.w.state.in_pinned_container(s.pane.as_str()), "{why}");
            let home = s.w.state.tabs[&s.pane].pinned_url.as_deref();
            assert_eq!(home, Some(HOME), "{why}");
            assert!(!listed(&s.w).contains(&HOME), "{why}");
        }
    }
}

#[test]
fn closing_the_window_or_every_tab_lists_the_page_of_the_pane() {
    for first in [Pinned::Row, Pinned::Folder] {
        for again in PINNED {
            for pane in PANES {
                let why = format!("{first:?}, again as {again:?}, {pane:?}");
                let mut s = Split::with_pane_pinned_again(first, again, pane);
                let (page, window) = (s.page(), s.two.clone());
                act_and_lose_nothing(&mut s.w, Action::CloseWindow { window }, &why);
                s.w.act(Action::ReopenClosed { window: None });
                assert!(is_open(&s.w, &page), "{why}: the window came back");

                let mut s = Split::with_pane_pinned_again(first, again, pane);
                let close = Action::CloseTabs {
                    tabs: vec![s.beside.clone(), s.front.clone(), s.pane.clone()],
                    last_closes_window: false,
                };
                act_and_lose_nothing(&mut s.w, close, &why);
                assert!(listed(&s.w).contains(&page.as_str()), "{why}");
            }
        }
    }
}
