use crate::common::{self, World};
use ardia_state::actions::Action;

#[test]
fn empty_cards_hide_only_when_new_tab_opens_the_command_bar() {
    let mut world = World::new();
    let window = world.open();
    let page = world.open_tab(&window, "https://a.test/");
    let card = world.open_tab(&window, "");
    let shown = |w: &World| {
        let tab = w.state.tab(card.as_str()).expect("the card").clone();
        (
            w.state.is_empty_card_tab(&tab),
            w.state.hidden_empty_card(&tab),
        )
    };
    world.set_setting("newTabOpens", "page");
    world.set_setting("minimalismMode", false);
    assert_eq!(shown(&world), (true, false));
    world.set_setting("newTabOpens", "commandBar");
    assert_eq!(shown(&world), (true, true));
    world.set_setting("newTabOpens", "page");
    world.set_setting("minimalismMode", true);
    assert_eq!(shown(&world), (true, true));
    let tab = world.state.tab(page.as_str()).expect("the page").clone();
    assert!(!world.state.hidden_empty_card(&tab));
}

#[test]
fn closing_never_lands_on_a_hidden_empty_card_and_numbers_skip_it() {
    let mut world = World::new();
    let window = world.open();
    world.set_setting("newTabOpens", "commandBar");
    world.set_setting("afterClosingTab", "tabBelow");
    let first = world.open_tab(&window, "https://a.test/");
    let card = world.open_tab(&window, "");
    let last = world.open_tab(&window, "https://c.test/");
    world.act(Action::ActivateTab { tab: first.clone() });
    world.close(&[&first]);
    assert_eq!(world.active(&window), last);
    world.act(Action::SelectTabAt {
        window: window.clone(),
        index: Some(0),
    });
    assert_ne!(world.active(&window), card);
}

fn kept_tab(world: &mut World, window: &ardia_state::WindowId) -> ardia_state::TabId {
    let snapshot = serde_json::from_value(serde_json::json!({
        "url": "", "profileId": world.default_profile(), "keptEmpty": true
    }))
    .expect("snapshot");
    world
        .act(Action::NewTab {
            window: window.clone(),
            tab: ardia_state::NewTab::restoring(snapshot),
        })
        .tab
        .expect("kept tab")
}

fn assert_kept(world: &World, tab: &ardia_state::TabId) {
    let tab = &world.state.tabs[tab];
    assert!(tab.url.is_empty());
    assert!(!world.state.is_empty_card_tab(tab));
    assert!(!world.state.hidden_empty_card(tab));
    assert_eq!(serde_json::to_value(tab).unwrap()["keptEmpty"], true);
}

#[test]
fn kept_empty_tabs_survive_session_duplicate_close_reopen_and_navigation() {
    let mut world = World::new();
    let window = world.open();
    world.set_setting("newTabOpens", "commandBar");
    let kept = kept_tab(&mut world, &window);
    assert_kept(&world, &kept);
    let mut world = World::from_state(common::reloaded(&world.state, world.now));
    world.ids = ardia_state::ids::IdGen::with_launch("relaunch");
    assert_kept(&world, &kept);
    let duplicate = world
        .act(Action::DuplicateTab {
            tab: kept.clone(),
            background: false,
        })
        .tab
        .unwrap();
    assert_ne!(duplicate, kept);
    assert_kept(&world, &duplicate);
    world.close(&[&duplicate]);
    let reopened = world
        .act(Action::ReopenClosed {
            window: Some(window),
        })
        .tab
        .unwrap();
    assert_ne!(reopened, kept);
    assert_kept(&world, &reopened);
    assert_kept(&world, &kept);
    world.act(Action::Navigate {
        tab: reopened.clone(),
        input: "https://page.test/".into(),
    });
    assert_eq!(
        serde_json::to_value(&world.state.tabs[&reopened])
            .unwrap()
            .get("keptEmpty"),
        None
    );
}

#[test]
fn clearing_and_undoing_kept_empty_tabs_restores_them() {
    let mut world = World::new();
    let window = world.open();
    let placeholder = world.active(&window);
    world.set_setting("newTabOpens", "commandBar");
    let kept = kept_tab(&mut world, &window);
    world.close(&[&placeholder]);
    world.act(Action::ClearUnpinned {
        window: window.clone(),
    });
    assert!(!world.state.tabs.contains_key(&kept));
    world.act(Action::UndoClear {
        window: window.clone(),
    });
    let restored = world.active(&window);
    assert_kept(&world, &restored);
}

#[test]
fn clearing_and_undoing_a_split_with_a_kept_empty_pane_restores_both_panes() {
    let mut world = World::new();
    let window = world.open();
    let placeholder = world.active(&window);
    world.set_setting("newTabOpens", "commandBar");
    let page = world.open_tab(&window, "https://a.test/");
    let kept = kept_tab(&mut world, &window);
    world.act(Action::SplitTabs {
        tabs: vec![page.clone(), kept.clone()],
        orientation: ardia_state::model::Orientation::Horizontal,
    });
    let other = world.open_tab(&window, "https://b.test/");
    world.act(Action::ActivateTab { tab: other });
    world.close(&[&placeholder]);
    world.act(Action::ClearUnpinned {
        window: window.clone(),
    });
    assert!(!world.state.tabs.contains_key(&kept));
    assert!(!world.state.tabs.contains_key(&page));
    world.act(Action::UndoClear {
        window: window.clone(),
    });
    let restored = world.state.windows[&window]
        .tab_ids
        .iter()
        .find(|t| world.state.tabs[*t].url.is_empty())
        .cloned()
        .expect("the kept pane comes back");
    assert_kept(&world, &restored);
    let split = world
        .state
        .split_of(restored.as_str())
        .expect("and its split with it");
    assert_eq!(split.tab_ids().len(), 2);
}

#[test]
fn a_closed_window_with_a_kept_empty_tab_can_be_reopened() {
    let mut world = World::new();
    let window = world.open();
    world.set_setting("newTabOpens", "commandBar");
    kept_tab(&mut world, &window);
    world.act(Action::CloseWindow { window });
    assert!(!world.state.closed.windows.is_empty());
    let reopened = world.act(Action::OpenLastWindowOrNew).window.unwrap();
    assert_kept(&world, &world.active(&reopened));
}

#[test]
fn kept_empty_pin_copies_keep_their_tab_state_in_another_window() {
    let mut world = World::new();
    let window = world.open();
    world.set_setting("newTabOpens", "commandBar");
    let other = world.open();
    let kept = kept_tab(&mut world, &window);
    world.act(Action::SetPin {
        tab: kept.clone(),
        pin: Some(ardia_state::model::TabPin::Row),
    });
    let source = &world.state.tabs[&kept];
    let copy = world
        .state
        .view_tabs(other.as_str(), None)
        .into_iter()
        .find(|tab| tab.pin_key() == source.pin_key())
        .expect("pin copy")
        .id
        .clone();
    assert_kept(&world, &copy);
}

#[test]
fn old_sessions_without_kept_empty_still_load() {
    let mut world = World::new();
    let window = world.open();
    let blank = world.open_tab(&window, "");
    let state = common::reloaded(&world.state, world.now);
    assert!(state.is_empty_card_tab(&state.tabs[&blank]));
}

#[test]
fn kept_empty_tabs_remain_after_switching_away_and_page_updates_clear_the_flag() {
    let mut world = World::new();
    let window = world.open();
    world.set_setting("newTabOpens", "commandBar");
    let kept = kept_tab(&mut world, &window);
    let other = world.open_tab(&window, "https://other.test/");
    world.act(Action::ActivateTab { tab: other });
    assert_kept(&world, &kept);
    world.act(Action::UpdatePage {
        tab: kept.clone(),
        update: ardia_state::actions::PageUpdate {
            url: Some("https://page.test/".into()),
            ..ardia_state::actions::PageUpdate::default()
        },
    });
    assert!(!world.state.tabs[&kept].kept_empty());
    let page = world
        .act(Action::NewTab {
            window,
            tab: ardia_state::NewTab {
                url: Some("https://page.test/".into()),
                empty: ardia_state::EmptyTab::Kept,
                ..ardia_state::NewTab::default()
            },
        })
        .tab
        .unwrap();
    assert!(!world.state.tabs[&page].kept_empty());
}

#[test]
fn returning_a_kept_empty_pin_to_its_address_drops_the_flag() {
    let mut world = World::new();
    let window = world.open();
    world.set_setting("newTabOpens", "commandBar");
    let kept = kept_tab(&mut world, &window);
    world.act(Action::SetPin {
        tab: kept.clone(),
        pin: Some(ardia_state::model::TabPin::Row),
    });
    world.act(Action::SetPinnedUrl {
        tab: kept.clone(),
        url: Some("https://pinned.test/".into()),
    });
    world.act(Action::ReturnToPinnedUrl { tab: kept.clone() });
    assert_eq!(world.state.tabs[&kept].url, "https://pinned.test/");
    assert!(!world.state.tabs[&kept].kept_empty());
}

#[test]
fn closing_a_group_of_kept_empty_tabs_records_and_reopens_it() {
    kept_empty_group_reopens(false);
}

#[test]
fn deleting_a_group_of_kept_empty_tabs_records_and_reopens_it() {
    kept_empty_group_reopens(true);
}

fn kept_empty_group_reopens(deleted: bool) {
    let mut world = World::new();
    let window = world.open();
    world.set_setting("newTabOpens", "commandBar");
    let first = kept_tab(&mut world, &window);
    let second = kept_tab(&mut world, &window);
    let group = world
        .act(Action::CreateGroup {
            tabs: vec![first.clone(), second.clone()],
            name: "Empty tabs".into(),
        })
        .group
        .unwrap();
    world.act(if deleted {
        Action::DeleteGroup { group }
    } else {
        Action::CloseGroup { group }
    });
    assert!(!world.state.tabs.contains_key(&first));
    assert!(!world.state.tabs.contains_key(&second));
    let entries = if deleted {
        &world.state.closed.deleted_groups
    } else {
        &world.state.closed.groups
    };
    let entry = entries
        .first()
        .expect("the kept group is recorded")
        .id
        .clone();
    world.act(Action::RestoreClosed {
        id: entry,
        window: Some(window),
    });
    let restored = world
        .state
        .groups
        .values()
        .find(|g| g.name == "Empty tabs")
        .expect("the group returns");
    assert_eq!(restored.tab_ids.len(), 2);
    for tab in &restored.tab_ids {
        assert_kept(&world, tab);
    }
}

#[test]
fn escape_does_not_remove_a_kept_empty_split_pane() {
    let mut world = World::new();
    let window = world.open();
    world.set_setting("newTabOpens", "commandBar");
    let page = world.open_tab(&window, "https://a.test/");
    let kept = kept_tab(&mut world, &window);
    world.act(Action::SplitTabs {
        tabs: vec![page, kept.clone()],
        orientation: ardia_state::model::Orientation::Horizontal,
    });
    let result = world.try_act(Action::RemoveEmptySplitPane { tab: kept.clone() });
    assert!(matches!(
        result,
        Err(ardia_state::actions::ActionError::Invalid(_))
    ));
    assert_kept(&world, &kept);
    assert_eq!(world.state.split_of(kept.as_str()).unwrap().pane_count(), 2);
}

#[test]
fn a_kept_empty_tab_reopened_into_little_ardia_shows_no_command_bar() {
    let mut world = World::new();
    let window = world.open();
    world.set_setting("newTabOpens", "commandBar");
    let kept = kept_tab(&mut world, &window);
    let little = world
        .act(Action::OpenWindow {
            kind: ardia_state::windows::WindowKind::LittleArdia,
            profile: None,
            url: Some("https://little.test/".into()),
            frame: None,
        })
        .window
        .unwrap();
    world.act(Action::MoveTab {
        tab: kept.clone(),
        window: little,
        index: 0,
    });
    world.close(&[&kept]);
    let reopened = world
        .act(Action::ReopenClosed { window: None })
        .tab
        .unwrap();
    assert_kept(&world, &reopened);
    let shown_in = world.state.tabs[&reopened].window_id.clone();
    assert!(!world.state.windows[&shown_in].chrome.command_bar.open);
}
