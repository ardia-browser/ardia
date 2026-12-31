use crate::common::{World, check_invariants};
use state::actions::{Action, NewTab};
use state::model::{TabLayout, TabPin};
use state::settings::{NewTabPosition, SettingsPatch, TabStripMode};
use state::splits::SplitSide;
use state::windows::WindowKind;
use state::{TabId, WindowId};

const POSITIONS: [NewTabPosition; 3] = [
    NewTabPosition::Top,
    NewTabPosition::NextToCurrent,
    NewTabPosition::Bottom,
];

const PINS: [TabPin; 2] = [TabPin::Row, TabPin::TILE];

fn index_of(w: &World, win: &WindowId, tab: &TabId) -> usize {
    w.order(win)
        .iter()
        .position(|t| t == tab)
        .expect("the tab is in the window")
}

fn pinned_window(position: NewTabPosition, pin: TabPin) -> (World, WindowId, TabId, Vec<TabId>) {
    let mut w = World::new();
    let win = w.open();
    w.set_setting("newTabPosition", position);
    let pinned = w.open_tab(&win, "https://pinned.example/");
    w.set_pin(&pinned, Some(pin));
    let regular: Vec<TabId> = ["a", "b", "c"]
        .iter()
        .map(|name| w.open_tab(&win, &format!("https://{name}.example/")))
        .collect();
    w.act(Action::ActivateTab {
        tab: pinned.clone(),
    });
    (w, win, pinned, regular)
}

fn first_unpinned(w: &World, win: &WindowId) -> TabId {
    w.order(win)
        .iter()
        .find(|t| !w.state.in_pinned_container(t.as_str()))
        .expect("an unpinned tab in the window")
        .clone()
}

fn positioned_index(
    w: &World,
    win: &WindowId,
    position: NewTabPosition,
    regular: &[TabId],
) -> usize {
    let before = w.order(win);
    match position {
        NewTabPosition::Bottom => before.len(),
        NewTabPosition::Top | NewTabPosition::NextToCurrent => before
            .iter()
            .position(|t| regular.contains(t))
            .expect("regular tabs in the window"),
    }
}

#[test]
fn a_link_clicked_on_a_pinned_tab_follows_new_tab_position() {
    for position in POSITIONS {
        for pin in PINS {
            let (mut w, win, pinned, regular) = pinned_window(position, pin);
            let expected = positioned_index(&w, &win, position, &regular);
            let link = w.open_child(&win, &pinned, "https://link.example/", true);
            assert_eq!(index_of(&w, &win, &link), expected, "{position:?}");
            assert_eq!(w.active(&win), pinned, "{position:?}");
            check_invariants(&w.state);
        }
    }
}

#[test]
fn background_links_from_a_pinned_tab_stack_in_order_at_the_end() {
    let (mut w, win, pinned, _) = pinned_window(NewTabPosition::Bottom, TabPin::Row);
    let first = w.open_child(&win, &pinned, "https://first.example/", true);
    let second = w.open_child(&win, &pinned, "https://second.example/", true);
    let third = w.open_child(&win, &pinned, "https://third.example/", true);
    let order = w.order(&win);
    assert_eq!(order[order.len() - 3..], [first, second, third]);
    assert_eq!(w.active(&win), pinned);
    check_invariants(&w.state);
}

#[test]
fn a_new_cmd_click_group_from_a_pinned_tab_stays_just_below_the_pinned_tabs() {
    let (mut w, win, pinned, _) = pinned_window(NewTabPosition::Bottom, TabPin::Row);
    let below = first_unpinned(&w, &win);
    w.set_setting("cmdClickCreatesTabGroup", true);
    let first = w.open_child(&win, &pinned, "https://first.example/", true);
    let second = w.open_child(&win, &pinned, "https://second.example/", true);
    let at = index_of(&w, &win, &first);
    assert_eq!(
        w.order(&win)[at..at + 3],
        [first.clone(), second.clone(), below]
    );
    let group = w
        .state
        .group_of(first.as_str())
        .expect("the clicks made a group");
    assert_eq!(group.tab_ids, [first, second]);
    assert_eq!(group.pinned_opener_id.as_ref(), Some(&pinned));
    check_invariants(&w.state);
}

#[test]
fn a_split_opened_from_a_pinned_tab_stays_just_below_the_pinned_tabs() {
    for pin in PINS {
        let (mut w, win, _, _) = pinned_window(NewTabPosition::Bottom, pin);
        let below = first_unpinned(&w, &win);
        let pane = w
            .act(Action::OpenSplitPane {
                window: win.clone(),
                side: SplitSide::Right,
                url: Some("https://split.example/".into()),
            })
            .tab
            .expect("a pane");
        assert_eq!(index_of(&w, &win, &pane) + 1, index_of(&w, &win, &below));
        check_invariants(&w.state);
    }
}

#[test]
fn a_link_the_page_opens_in_a_split_stays_just_below_the_pinned_tabs() {
    for pin in PINS {
        let (mut w, win, pinned, _) = pinned_window(NewTabPosition::Bottom, pin);
        let below = first_unpinned(&w, &win);
        let link = w
            .act(Action::NewTab {
                window: win.clone(),
                tab: NewTab {
                    url: Some("https://split.example/".into()),
                    opener: Some(pinned),
                    background: true,
                    opens_split: true,
                    ..NewTab::default()
                },
            })
            .tab
            .expect("a tab");
        assert_eq!(index_of(&w, &win, &link) + 1, index_of(&w, &win, &below));
        check_invariants(&w.state);
    }
}

#[test]
fn a_link_from_a_pinned_folder_tab_goes_to_the_end_under_bottom() {
    let mut w = World::new();
    let win = w.open();
    w.set_setting("newTabPosition", NewTabPosition::Bottom);
    let member = w.open_tab(&win, "https://member.example/");
    w.act(Action::GroupTabs {
        tabs: vec![member.clone()],
        name: "Pinned".into(),
        pinned: true,
    });
    w.open_tab(&win, "https://a.example/");
    w.open_tab(&win, "https://b.example/");
    w.act(Action::ActivateTab {
        tab: member.clone(),
    });
    let link = w.open_child(&win, &member, "https://link.example/", true);
    assert_eq!(index_of(&w, &win, &link), w.order(&win).len() - 1);
    check_invariants(&w.state);
}

#[test]
fn a_link_opened_in_front_from_a_pinned_tab_follows_new_tab_position() {
    for position in POSITIONS {
        let (mut w, win, pinned, regular) = pinned_window(position, TabPin::Row);
        let expected = positioned_index(&w, &win, position, &regular);
        let link = w.open_child(&win, &pinned, "https://front.example/", false);
        assert_eq!(index_of(&w, &win, &link), expected, "{position:?}");
        assert_eq!(w.active(&win), link, "{position:?}");
        check_invariants(&w.state);
    }
}

#[test]
fn a_little_ardia_page_a_pinned_tab_opened_follows_new_tab_position_when_it_opens_in_ardia() {
    for position in POSITIONS {
        let (mut w, win, pinned, regular) = pinned_window(position, TabPin::Row);
        let little = w
            .act(Action::OpenWindow {
                kind: WindowKind::LittleArdia,
                profile: None,
                url: None,
                frame: None,
            })
            .window
            .expect("a Little Ardia window");
        let page = w
            .act(Action::NewTab {
                window: little.clone(),
                tab: NewTab {
                    url: Some("https://little.example/".into()),
                    opener: Some(pinned),
                    ..NewTab::default()
                },
            })
            .tab
            .expect("a page in Little Ardia");
        let expected = positioned_index(&w, &win, position, &regular);
        w.act(Action::PromoteLittleArdia { window: little });
        assert_eq!(index_of(&w, &win, &page), expected, "{position:?}");
        check_invariants(&w.state);
    }
}

fn genius_window() -> (World, WindowId, TabId, Vec<TabId>) {
    let mut w = World::new();
    w.act(Action::UpdateSettings {
        patch: SettingsPatch::new()
            .set("tabLayout", TabLayout::Top)
            .set("tabStripMode", TabStripMode::Genius),
        from_sync: false,
    });
    let win = w.open();
    let pinned = w.open_tab(&win, "https://pinned.example/");
    w.set_pin(&pinned, Some(TabPin::Row));
    let regular: Vec<TabId> = ["a", "b", "c"]
        .iter()
        .map(|name| w.open_tab(&win, &format!("https://{name}.example/")))
        .collect();
    w.act(Action::ActivateTab {
        tab: pinned.clone(),
    });
    (w, win, pinned, regular)
}

#[test]
fn the_untouched_genius_strip_keeps_pinned_links_first_in_the_regular_list() {
    let (mut w, win, pinned, _) = genius_window();
    let expected = w
        .order(&win)
        .iter()
        .position(|t| !w.state.in_pinned_container(t.as_str()))
        .expect("a regular tab in the window");
    let background = w.open_child(&win, &pinned, "https://link.example/", true);
    assert_eq!(index_of(&w, &win, &background), expected);
    let foreground = w.open_child(&win, &pinned, "https://front.example/", false);
    assert_eq!(index_of(&w, &win, &foreground), expected);
    assert_eq!(index_of(&w, &win, &background), expected + 1);
    check_invariants(&w.state);
}

#[test]
fn a_chosen_bottom_still_wins_over_the_genius_default() {
    let (mut w, win, pinned, _) = genius_window();
    w.set_setting("newTabPosition", NewTabPosition::Bottom);
    let link = w.open_child(&win, &pinned, "https://link.example/", true);
    let order = w.order(&win);
    assert_eq!(index_of(&w, &win, &link), order.len() - 1);
    check_invariants(&w.state);
}
