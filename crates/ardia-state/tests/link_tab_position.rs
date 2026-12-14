mod common;

use ardia_state::actions::Action;
use ardia_state::model::{TabLayout, TabPin};
use ardia_state::settings::{NewTabPosition, SettingsPatch, TabStripMode};
use ardia_state::{TabId, WindowId};
use common::World;

fn window(position: NewTabPosition, follow: bool, grouping: bool) -> (World, WindowId, TabId) {
    let mut w = World::new();
    w.act(Action::UpdateSettings {
        patch: SettingsPatch::new()
            .set("newTabPosition", position)
            .set("linksFollowNewTabPosition", follow)
            .set("cmdClickCreatesTabGroup", grouping),
        from_sync: false,
    });
    let win = w.open();
    w.open_tab(&win, "https://a.example");
    w.open_tab(&win, "https://b.example");
    w.open_tab(&win, "https://c.example");
    let opener = w.order(&win)[1].clone();
    (w, win, opener)
}

fn links(w: &mut World, win: &WindowId, opener: &TabId, count: usize) -> Vec<TabId> {
    (0..count)
        .map(|i| w.open_child(win, opener, &format!("https://link{i}.example"), true))
        .collect()
}

fn after(w: &World, win: &WindowId, tab: &TabId, count: usize) -> Vec<TabId> {
    let order = w.order(win);
    let at = order.iter().position(|t| t == tab).expect("tab in window");
    order[at + 1..(at + 1 + count).min(order.len())].to_vec()
}

#[test]
fn links_open_at_the_top_when_asked() {
    let (mut w, win, opener) = window(NewTabPosition::Top, true, false);
    let behind = w.open_child(&win, &opener, "https://d.example", true);
    assert_eq!(w.order(&win).first(), Some(&behind));
    let in_front = w.open_child(&win, &opener, "https://e.example", false);
    assert_eq!(w.order(&win).first(), Some(&in_front));
}

#[test]
fn links_open_at_the_bottom_when_asked() {
    let (mut w, win, opener) = window(NewTabPosition::Bottom, true, false);
    assert_ne!(w.order(&win).last(), Some(&opener));
    let behind = w.open_child(&win, &opener, "https://d.example", true);
    assert_eq!(w.order(&win).last(), Some(&behind));
}

#[test]
fn links_open_beside_their_page_by_default() {
    for position in [NewTabPosition::Top, NewTabPosition::Bottom] {
        let (mut w, win, opener) = window(position, false, false);
        let opened = links(&mut w, &win, &opener, 3);
        assert_eq!(after(&w, &win, &opener, 3), opened, "{position:?}");
    }
}

#[test]
fn below_the_current_tab_keeps_links_in_the_order_you_opened_them() {
    let (mut w, win, opener) = window(NewTabPosition::NextToCurrent, true, false);
    w.act(Action::ActivateTab {
        tab: opener.clone(),
    });
    let opened = links(&mut w, &win, &opener, 3);
    assert_eq!(after(&w, &win, &opener, 3), opened);
}

#[test]
fn a_link_that_starts_a_group_with_its_page_stays_beside_it() {
    let (mut w, win, opener) = window(NewTabPosition::Top, true, true);
    let child = w.open_child(&win, &opener, "https://d.example", true);
    assert!(
        w.state
            .group_of(child.as_str())
            .is_some_and(|g| g.tab_ids.contains(&opener))
    );
    assert_eq!(after(&w, &win, &opener, 1), [child]);
}

#[test]
fn a_link_from_a_grouped_page_stays_beside_it() {
    let (mut w, win, opener) = window(NewTabPosition::Top, true, false);
    let sibling = w.order(&win)[2].clone();
    let group = w
        .act(Action::CreateGroup {
            tabs: vec![opener.clone(), sibling],
            name: "Work".into(),
        })
        .group
        .expect("group");
    let in_front = w.open_child(&win, &opener, "https://d.example", false);
    assert_eq!(
        w.state.group_of(in_front.as_str()).map(|g| g.id.clone()),
        Some(group)
    );
    assert_eq!(after(&w, &win, &opener, 1), [in_front]);
}

#[test]
fn links_from_a_pinned_tab_keep_their_order() {
    let (mut w, win, _) = window(NewTabPosition::Top, true, false);
    let pinned = w.open_tab(&win, "https://mail.example");
    w.act(Action::SetPin {
        tab: pinned.clone(),
        pin: Some(TabPin::Row),
    });
    let opened = links(&mut w, &win, &pinned, 3);
    let order = w.order(&win);
    let first = order
        .iter()
        .position(|t| t == &opened[0])
        .expect("first link");
    assert_eq!(order[first..first + 3], opened[..]);
}

#[test]
fn a_foreground_link_follows_the_position_even_when_cmd_click_groups() {
    let (mut w, win, opener) = window(NewTabPosition::Top, true, true);
    let in_front = w.open_child(&win, &opener, "https://d.example", false);
    assert!(w.state.group_of(in_front.as_str()).is_none());
    assert_eq!(w.order(&win).first(), Some(&in_front));
}

#[test]
fn genius_keeps_links_beside_their_page_until_you_choose_a_position() {
    let mut w = World::new();
    w.act(Action::UpdateSettings {
        patch: SettingsPatch::new()
            .set("tabLayout", TabLayout::Top)
            .set("tabStripMode", TabStripMode::Genius)
            .set("linksFollowNewTabPosition", true)
            .set("cmdClickCreatesTabGroup", false),
        from_sync: false,
    });
    let win = w.open();
    for host in ["a", "b", "c", "d"] {
        w.open_tab(&win, &format!("https://{host}.example"));
    }
    let opener = w.order(&win)[1].clone();
    w.act(Action::ActivateTab {
        tab: opener.clone(),
    });
    let behind = w.open_child(&win, &opener, "https://e.example", true);
    assert_eq!(after(&w, &win, &opener, 1), [behind]);
}
