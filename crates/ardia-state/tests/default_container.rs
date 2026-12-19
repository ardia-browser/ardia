mod common;

use ardia_state::actions::{Action, ActionError, NewTab, PageUpdate};
use ardia_state::model::TabPin;
use ardia_state::settings::SettingsPatch;
use ardia_state::tabs::TabSnapshot;
use ardia_state::windows::WindowKind;
use ardia_state::{ContainerId, ProfileId, TabId, WindowId};
use common::{World, check_invariants, reloaded};

fn container(w: &World, profile: &ProfileId, name: &str) -> ContainerId {
    w.state.profiles[profile]
        .containers
        .iter()
        .find(|c| c.name == name)
        .expect("a default container")
        .id
        .clone()
}

fn set_default(w: &mut World, profile: &ProfileId, to: Option<&ContainerId>) {
    w.act(Action::SetDefaultContainer {
        profile: profile.clone(),
        container: to.cloned(),
    });
}

fn with_work_default() -> (World, WindowId, ProfileId, ContainerId) {
    let mut w = World::new();
    let window = w.open();
    let home = w.default_profile();
    let work = container(&w, &home, "Work");
    set_default(&mut w, &home, Some(&work));
    (w, window, home, work)
}

fn new_tab(w: &mut World, window: &WindowId, tab: NewTab) -> TabId {
    w.act(Action::NewTab {
        window: window.clone(),
        tab,
    })
    .tab
    .expect("a tab")
}

fn in_container(w: &mut World, tab: &TabId, to: Option<&ContainerId>) {
    w.act(Action::MoveTabToContainer {
        tab: tab.clone(),
        container: to.cloned(),
    });
}

fn side_profile(w: &mut World) -> ProfileId {
    w.act(Action::CreateProfile {
        name: "Side".into(),
        color: None,
        icon: None,
    })
    .profile
    .expect("a profile")
}

#[test]
fn without_a_default_new_tabs_open_outside_any_container() {
    let mut w = World::new();
    let window = w.open();
    let tab = w.open_tab(&window, "https://meet.example/");
    assert_eq!(w.state.tabs[&tab].container_id, None);
    assert!(
        w.state.profiles[&w.default_profile()]
            .default_container()
            .is_none()
    );
}

#[test]
fn new_tabs_and_typed_links_open_in_the_spaces_default_container() {
    let (mut w, window, _, work) = with_work_default();
    let blank = new_tab(&mut w, &window, NewTab::default());
    let typed = w.open_tab(&window, "https://meet.example/");
    for tab in [&blank, &typed] {
        assert_eq!(w.state.tabs[tab].container_id.as_ref(), Some(&work));
    }
    check_invariants(&w.state);
}

#[test]
fn a_new_window_and_little_ardia_start_in_the_default_container() {
    let (mut w, _, home, work) = with_work_default();
    for kind in [WindowKind::Main, WindowKind::LittleArdia] {
        let opened = w
            .act(Action::OpenWindow {
                kind,
                profile: Some(home.clone()),
                url: Some("https://meet.example/".into()),
                frame: None,
            })
            .window
            .expect("a window");
        let tab = w.active(&opened);
        assert_eq!(w.state.tabs[&tab].container_id.as_ref(), Some(&work));
    }
}

#[test]
fn a_container_picked_by_hand_wins_over_the_default() {
    let (mut w, window, home, _) = with_work_default();
    let banking = container(&w, &home, "Banking");
    for (picked, expected) in [(Some(&banking), Some(&banking)), (None, None)] {
        let before = w.order(&window);
        w.act(Action::OpenInContainer {
            profile: home.clone(),
            container: picked.cloned(),
            window: Some(window.clone()),
            url: None,
            new_window: false,
        });
        let made = w
            .order(&window)
            .into_iter()
            .find(|id| !before.contains(id))
            .expect("a new tab");
        assert_eq!(w.state.tabs[&made].container_id.as_ref(), expected);
    }
    let chosen = new_tab(
        &mut w,
        &window,
        NewTab {
            container: Some(None),
            ..NewTab::default()
        },
    );
    assert_eq!(w.state.tabs[&chosen].container_id, None);
}

#[test]
fn a_link_keeps_its_openers_container_even_when_that_is_none() {
    let (mut w, window, home, _) = with_work_default();
    let shopping = container(&w, &home, "Shopping");
    let opener = w.open_tab(&window, "https://shop.example/");
    in_container(&mut w, &opener, Some(&shopping));
    let child = w.open_child(&window, &opener, "https://shop.example/item", false);
    assert_eq!(w.state.tabs[&child].container_id.as_ref(), Some(&shopping));
    in_container(&mut w, &opener, None);
    let child = w.open_child(&window, &opener, "https://shop.example/cart", true);
    assert_eq!(w.state.tabs[&child].container_id, None);
}

#[test]
fn a_link_from_another_space_takes_the_default_of_the_space_it_opens_in() {
    let mut w = World::new();
    let window = w.open();
    let home = w.default_profile();
    let opener = w.open_tab(&window, "https://a.example/");
    let banking = container(&w, &home, "Banking");
    in_container(&mut w, &opener, Some(&banking));
    let side = side_profile(&mut w);
    let side_work = container(&w, &side, "Work");
    set_default(&mut w, &side, Some(&side_work));
    w.act(Action::SwitchProfile {
        window: window.clone(),
        profile: side.clone(),
    });
    let crossed = new_tab(
        &mut w,
        &window,
        NewTab {
            url: Some("https://b.example/".into()),
            opener: Some(opener),
            require_profile: Some(side.clone()),
            ..NewTab::default()
        },
    );
    assert_eq!(w.state.tabs[&crossed].profile_id, side);
    assert_eq!(w.state.tabs[&crossed].container_id, Some(side_work));
}

#[test]
fn private_windows_never_take_the_original_spaces_default() {
    let (mut w, _, _, _) = with_work_default();
    let private = w
        .act(Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile: None,
            url: Some("https://meet.example/".into()),
            frame: None,
        })
        .window
        .expect("a private window");
    let first = w.active(&private);
    let second = w.open_tab(&private, "https://b.example/");
    for tab in [first, second] {
        assert!(w.state.tabs[&tab].profile_id.is_incognito());
        assert_eq!(w.state.tabs[&tab].container_id, None);
    }
}

#[test]
fn a_pinned_tab_and_its_mirrored_copy_keep_the_pins_own_container() {
    let (mut w, first, _, work) = with_work_default();
    let tab = w.open_tab(&first, "https://mail.example/");
    assert_eq!(w.state.tabs[&tab].container_id.as_ref(), Some(&work));
    in_container(&mut w, &tab, None);
    w.act(Action::SetPin {
        tab: tab.clone(),
        pin: Some(TabPin::TILE),
    });
    let second = w.open();
    let copy = w
        .state
        .view_tabs(second.as_str(), None)
        .into_iter()
        .find(|t| t.pin.is_some() && t.url.starts_with("https://mail.example"))
        .map(|t| t.id.clone())
        .expect("the pin is mirrored");
    assert_ne!(copy, tab);
    assert_eq!(w.state.tabs[&copy].container_id, None);
    assert_eq!(w.state.tabs[&tab].container_id, None);
    check_invariants(&w.state);
}

#[test]
fn a_new_pin_starts_in_the_default_and_its_mirrored_copy_shares_it() {
    let (mut w, first, _, work) = with_work_default();
    let tab = new_tab(
        &mut w,
        &first,
        NewTab {
            url: Some("https://docs.example/".into()),
            pin: Some(TabPin::TILE),
            ..NewTab::default()
        },
    );
    assert_eq!(w.state.tabs[&tab].container_id.as_ref(), Some(&work));
    let second = w.open();
    let copy = w
        .state
        .view_tabs(second.as_str(), None)
        .into_iter()
        .find(|t| t.pin.is_some() && t.url.starts_with("https://docs.example"))
        .map(|t| t.id.clone())
        .expect("the pin is mirrored");
    assert_ne!(copy, tab);
    assert_eq!(w.state.tabs[&copy].container_id.as_ref(), Some(&work));
    check_invariants(&w.state);
}

#[test]
fn a_top_app_popping_out_leaves_its_home_in_the_tiles_own_container() {
    let (mut w, window, _, _) = with_work_default();
    let tile = w.open_tab(&window, "https://app.example.com/#/home");
    in_container(&mut w, &tile, None);
    w.act(Action::SetPin {
        tab: tile.clone(),
        pin: Some(TabPin::TILE),
    });
    w.act(Action::ToggleReopenAtPinnedUrl { tab: tile.clone() });
    w.act(Action::UpdatePage {
        tab: tile.clone(),
        update: PageUpdate {
            url: Some("https://app.example.com/settings".into()),
            ..PageUpdate::default()
        },
    });
    let before: Vec<TabId> = w.state.tabs.keys().cloned().collect();
    w.act(Action::PopOutTopApp { tab: tile.clone() });
    let home = w
        .state
        .tabs
        .values()
        .find(|t| !before.contains(&t.id))
        .expect("the tile's home reopens beside it");
    assert!(home.pin.is_some());
    assert_eq!(home.container_id, None);
    check_invariants(&w.state);
}

#[test]
fn a_closed_tab_reopens_in_its_own_container_not_the_default() {
    let mut w = World::new();
    let window = w.open();
    let home = w.default_profile();
    let tab = w.open_tab(&window, "https://a.example/");
    w.open_tab(&window, "https://b.example/");
    w.close(&[&tab]);
    let work = container(&w, &home, "Work");
    set_default(&mut w, &home, Some(&work));
    let reopened = w
        .act(Action::ReopenClosed {
            window: Some(window),
        })
        .tab
        .expect("the closed tab reopens");
    assert_eq!(w.state.tabs[&reopened].container_id, None);
}

#[test]
fn a_tab_moved_into_a_space_is_not_a_new_tab_and_takes_no_default() {
    let mut w = World::new();
    let window = w.open();
    let tab = w.open_tab(&window, "https://a.example/");
    w.open_tab(&window, "https://b.example/");
    let side = side_profile(&mut w);
    let side_work = container(&w, &side, "Work");
    set_default(&mut w, &side, Some(&side_work));
    w.act(Action::MoveTabsToProfile {
        tabs: vec![tab.clone()],
        profile: side.clone(),
        before: None,
        background: true,
    });
    assert_eq!(w.state.tabs[&tab].profile_id, side);
    assert_eq!(w.state.tabs[&tab].container_id, None);
}

#[test]
fn deleting_the_default_container_sets_the_default_back_to_none() {
    let (mut w, window, home, work) = with_work_default();
    let personal = container(&w, &home, "Personal");
    w.act(Action::DeleteContainer {
        profile: home.clone(),
        container: personal,
    });
    assert_eq!(
        w.state.profiles[&home].default_container_id.as_ref(),
        Some(&work)
    );
    w.act(Action::DeleteContainer {
        profile: home.clone(),
        container: work,
    });
    assert_eq!(w.state.profiles[&home].default_container_id, None);
    let tab = w.open_tab(&window, "https://meet.example/");
    assert_eq!(w.state.tabs[&tab].container_id, None);
    check_invariants(&w.state);
}

#[test]
fn only_a_container_of_that_space_can_be_its_default() {
    let mut w = World::new();
    let home = w.default_profile();
    let side = side_profile(&mut w);
    let foreign = container(&w, &side, "Work");
    for wrong in [foreign, ContainerId::new("ghost")] {
        let result = w.try_act(Action::SetDefaultContainer {
            profile: home.clone(),
            container: Some(wrong),
        });
        assert!(matches!(result, Err(ActionError::NoContainer(_))));
    }
    let missing = w.try_act(Action::SetDefaultContainer {
        profile: ProfileId::new("nobody"),
        container: None,
    });
    assert!(matches!(missing, Err(ActionError::NoProfile(_))));
    assert_eq!(w.state.profiles[&home].default_container_id, None);
}

#[test]
fn the_default_container_survives_a_save_and_a_reload() {
    let (w, _, home, work) = with_work_default();
    let saved = w.state.to_session_value();
    assert_eq!(
        saved["profiles"][home.as_str()]["defaultContainerId"],
        serde_json::json!(work.as_str())
    );
    let mut w = World::from_state(reloaded(&w.state, w.now));
    assert_eq!(
        w.state.profiles[&home].default_container().map(|c| &c.id),
        Some(&work)
    );
    set_default(&mut w, &home, None);
    let saved = w.state.to_session_value();
    assert!(
        saved["profiles"][home.as_str()]
            .get("defaultContainerId")
            .is_none()
    );
}

#[test]
fn a_tab_shared_into_a_new_window_keeps_its_own_container() {
    let mut w = World::new();
    let window = w.open();
    let home = w.default_profile();
    let tab = w.open_tab(&window, "https://a.example/");
    w.act(Action::UpdateSettings {
        patch: SettingsPatch::new().set("shareTabsAcrossWindows", true),
        from_sync: false,
    });
    let work = container(&w, &home, "Work");
    set_default(&mut w, &home, Some(&work));
    let _second = w.open();
    let copies: Vec<_> = w
        .state
        .tabs
        .values()
        .filter(|t| t.pin_key() == tab.as_str())
        .collect();
    assert!(copies.len() >= 2, "the tab is listed in both windows");
    assert!(copies.iter().all(|t| t.container_id.is_none()));
}

fn banking_snapshot(w: &World, home: &ProfileId) -> Box<TabSnapshot> {
    let banking = container(w, home, "Banking");
    Box::new(
        serde_json::from_value(serde_json::json!({
            "url": "https://bank.example/",
            "profileId": home.as_str(),
            "containerId": banking.as_str(),
        }))
        .expect("a snapshot"),
    )
}

#[test]
fn a_tab_asked_for_no_container_ignores_its_snapshots_container() {
    let (mut w, window, home, _) = with_work_default();
    let snapshot = banking_snapshot(&w, &home);
    let tab = new_tab(
        &mut w,
        &window,
        NewTab {
            snapshot: Some(snapshot),
            container: Some(None),
            ..NewTab::default()
        },
    );
    assert_eq!(w.state.tabs[&tab].container_id, None);
}

#[test]
fn a_restored_tab_keeps_its_snapshots_container_when_its_opener_has_none() {
    let (mut w, window, home, _) = with_work_default();
    let opener = w.open_tab(&window, "https://plain.example/");
    in_container(&mut w, &opener, None);
    let snapshot = banking_snapshot(&w, &home);
    let tab = new_tab(
        &mut w,
        &window,
        NewTab {
            snapshot: Some(snapshot),
            opener: Some(opener),
            ..NewTab::default()
        },
    );
    assert_eq!(
        w.state.tabs[&tab].container_id,
        Some(container(&w, &home, "Banking"))
    );
}
