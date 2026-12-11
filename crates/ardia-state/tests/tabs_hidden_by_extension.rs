mod common;

use ardia_state::actions::{Action, PageUpdate};
use ardia_state::ids::{TabId, WindowId};
use ardia_state::model::{Orientation, TabPin};
use ardia_state::persistence::session::{LoadOptions, session_from_doc};
use ardia_state::settings::{AfterClosingTab, SettingsPatch};
use ardia_state::state::BrowserState;
use common::{T0, World, reloaded};

fn hide(world: &mut World, tab: &TabId, hidden: bool) {
    world.act(Action::UpdatePage {
        tab: tab.clone(),
        update: PageUpdate {
            hidden_by_extension: Some(hidden),
            ..PageUpdate::default()
        },
    });
}

fn after_closing(world: &mut World, choice: AfterClosingTab) {
    world.act(Action::UpdateSettings {
        patch: SettingsPatch::new().set("afterClosingTab", choice),
        from_sync: false,
    });
}

fn window_with(world: &mut World, urls: &[&str]) -> (WindowId, Vec<TabId>) {
    let window = world.open();
    let blank = world.active(&window);
    let tabs: Vec<TabId> = urls.iter().map(|u| world.open_tab(&window, u)).collect();
    world.close(&[&blank]);
    assert_eq!(world.order(&window), tabs);
    (window, tabs)
}

#[test]
fn a_hidden_tab_is_not_listed_until_shown() {
    let mut world = World::new();
    let (window, tabs) = window_with(&mut world, &["https://a.test/", "https://b.test/"]);
    hide(&mut world, &tabs[0], true);
    assert!(!world.state.tabs[&tabs[0]].listed());
    assert_eq!(
        world.state.hidden_tabs_in(window.as_str()),
        vec![tabs[0].clone()]
    );
    assert_eq!(world.state.listed_tab_count(&tabs), 1);
    hide(&mut world, &tabs[0], false);
    assert!(world.state.tabs[&tabs[0]].listed());
    assert!(world.state.hidden_tabs_in(window.as_str()).is_empty());
}

#[test]
fn auto_clean_up_never_archives_a_hidden_tab() {
    let mut world = World::new();
    let (window, tabs) = window_with(
        &mut world,
        &[
            "https://old.test/",
            "https://twin.test/",
            "https://twin.test/",
            "https://new.test/",
        ],
    );
    hide(&mut world, &tabs[0], true);
    hide(&mut world, &tabs[2], true);
    let later = world.now + 48 * 60 * 60 * 1000;
    let idle =
        ardia_state::auto_clean_up::candidates(&world.state, &window, 60 * 60 * 1000, later, None);
    assert!(!idle.contains(&tabs[0]), "a hidden tab ages but stays");
    assert!(!idle.contains(&tabs[2]), "a hidden copy stays");
    assert!(idle.contains(&tabs[1]), "a visible idle tab still goes");
    assert!(!idle.contains(&tabs[3]), "the active tab stays");
}

#[test]
fn clean_up_and_close_duplicates_leave_hidden_tabs_open() {
    let mut world = World::new();
    let (window, tabs) = window_with(
        &mut world,
        &["https://a.test/", "https://a.test/", "https://b.test/"],
    );
    hide(&mut world, &tabs[0], true);
    world.act(Action::CloseDuplicateTabs {
        window: window.clone(),
    });
    assert!(world.state.tabs.contains_key(&tabs[0]), "hidden copy kept");
    assert!(
        world.state.tabs.contains_key(&tabs[1]),
        "a hidden copy doesn't make the visible one a duplicate"
    );
    world.act(Action::ClearUnpinned { window });
    assert!(world.state.tabs.contains_key(&tabs[0]), "Clean Up keeps it");
    assert!(!world.state.tabs.contains_key(&tabs[1]));
}

#[test]
fn closing_the_active_tab_never_selects_a_hidden_one() {
    for choice in AfterClosingTab::ALL.iter().copied() {
        let mut world = World::new();
        after_closing(&mut world, choice);
        let (window, tabs) = window_with(
            &mut world,
            &[
                "https://a.test/",
                "https://b.test/",
                "https://c.test/",
                "https://d.test/",
            ],
        );
        world.act(Action::ActivateTab {
            tab: tabs[1].clone(),
        });
        world.act(Action::ActivateTab {
            tab: tabs[2].clone(),
        });
        hide(&mut world, &tabs[1], true);
        hide(&mut world, &tabs[3], true);
        world.close(&[&tabs[2]]);
        let next = world.active(&window);
        assert!(world.state.tabs[&next].listed(), "{choice:?} picked {next}");
    }
}

#[test]
fn closing_the_last_listed_tab_keeps_the_window_and_its_hidden_tabs() {
    let mut world = World::new();
    let (window, tabs) = window_with(&mut world, &["https://shown.test/", "https://kept.test/"]);
    world.act(Action::ActivateTab {
        tab: tabs[0].clone(),
    });
    hide(&mut world, &tabs[1], true);
    world.act(Action::CloseTabs {
        tabs: vec![tabs[0].clone()],
        last_closes_window: true,
    });
    assert!(world.state.windows.contains_key(&window), "window stays");
    assert!(world.state.tabs.contains_key(&tabs[1]), "hidden tab stays");
    let active = world.active(&window);
    assert_ne!(active, tabs[1], "the hidden tab isn't put on screen");
    assert!(world.state.tabs[&active].url.is_empty(), "a new tab opens");
}

#[test]
fn next_tab_and_numbers_skip_hidden_tabs() {
    let mut world = World::new();
    let (window, tabs) = window_with(
        &mut world,
        &["https://a.test/", "https://b.test/", "https://c.test/"],
    );
    world.act(Action::ActivateTab {
        tab: tabs[0].clone(),
    });
    hide(&mut world, &tabs[1], true);
    world.act(Action::CycleTab {
        window: window.clone(),
        delta: 1,
    });
    assert_eq!(world.active(&window), tabs[2], "next tab steps over it");
    world.act(Action::CycleTab {
        window: window.clone(),
        delta: -1,
    });
    assert_eq!(world.active(&window), tabs[0], "previous tab steps over it");
    world.act(Action::SelectTabAt {
        window: window.clone(),
        index: Some(1),
    });
    assert_eq!(
        world.active(&window),
        tabs[2],
        "numbers skip the hidden tab"
    );
    world.act(Action::ActivateTab {
        tab: tabs[0].clone(),
    });
    hide(&mut world, &tabs[2], true);
    world.act(Action::SelectTabAt {
        window: window.clone(),
        index: None,
    });
    assert_eq!(world.active(&window), tabs[0], "the last number too");
}

#[test]
fn hidden_tabs_leave_the_open_tab_list_and_the_selection() {
    let mut world = World::new();
    let (window, tabs) = window_with(&mut world, &["https://a.test/", "https://b.test/"]);
    world.act(Action::SelectTabs {
        window: window.clone(),
        tabs: tabs.clone(),
    });
    hide(&mut world, &tabs[0], true);
    let selection = &world.state.windows[&window].chrome.selection;
    assert!(!selection.contains(&tabs[0]));
    assert!(selection.contains(&tabs[1]));
    let profile = world.state.windows[&window].profile_id.clone();
    let open: Vec<TabId> =
        ardia_state::tab_share::open_tabs_by_use(&world.state, &profile, &window)
            .into_iter()
            .map(|(t, _)| t.id.clone())
            .collect();
    assert!(!open.contains(&tabs[0]));
    assert!(open.contains(&tabs[1]));
}

#[test]
fn clean_up_of_the_only_listed_tab_opens_a_new_tab_instead_of_selecting_a_hidden_one() {
    let mut world = World::new();
    let (window, tabs) = window_with(&mut world, &["https://kept.test/", "https://shown.test/"]);
    world.act(Action::ActivateTab {
        tab: tabs[1].clone(),
    });
    hide(&mut world, &tabs[0], true);
    assert!(
        !world.state.tabs[&tabs[0]].page.is_asleep(),
        "the hidden tab is loaded"
    );
    world.act(Action::ClearUnpinned {
        window: window.clone(),
    });
    assert!(
        !world.state.tabs.contains_key(&tabs[1]),
        "the selected tab is cleared"
    );
    assert!(
        world.state.tabs.contains_key(&tabs[0]),
        "the hidden tab stays"
    );
    let active = world.active(&window);
    assert!(world.state.tabs[&active].listed(), "{active} is listed");
    assert!(world.state.tabs[&active].url.is_empty(), "a new tab opens");
}

#[test]
fn next_tab_from_a_hidden_active_tab_steps_to_its_neighbours() {
    let mut world = World::new();
    let (window, tabs) = window_with(
        &mut world,
        &[
            "https://a.test/",
            "https://b.test/",
            "https://c.test/",
            "https://d.test/",
        ],
    );
    for (delta, neighbour) in [(1, 2), (-1, 0)] {
        world.act(Action::ActivateTab {
            tab: tabs[1].clone(),
        });
        hide(&mut world, &tabs[1], true);
        assert_eq!(world.active(&window), tabs[1]);
        world.act(Action::CycleTab {
            window: window.clone(),
            delta,
        });
        assert_eq!(world.active(&window), tabs[neighbour], "delta {delta}");
        hide(&mut world, &tabs[1], false);
    }
    hide(&mut world, &tabs[1], true);
    world.act(Action::SelectTabAt {
        window: window.clone(),
        index: Some(1),
    });
    assert_eq!(world.active(&window), tabs[2], "numbers still skip it");
}

#[test]
fn a_hidden_copy_never_hides_the_listed_copy_in_another_window() {
    let mut world = World::new();
    let a = world.open();
    let b = world.open();
    world.act(Action::UpdateSettings {
        patch: SettingsPatch::new().set("shareTabsAcrossWindows", true),
        from_sync: false,
    });
    let page = world.open_tab(&a, "page.com");
    let copy = world
        .order(&b)
        .into_iter()
        .find(|id| world.state.tabs[id].url == "https://page.com")
        .expect("a copy in the other window");
    hide(&mut world, &copy, true);
    let profile = world.state.windows[&b].profile_id.clone();
    let open: Vec<TabId> = ardia_state::tab_share::open_tabs_by_use(&world.state, &profile, &b)
        .into_iter()
        .map(|(t, _)| t.id.clone())
        .collect();
    assert!(open.contains(&page), "{open:?}");
    assert!(!open.contains(&copy));
}

fn hide_for(world: &mut World, tab: &TabId, extension: &str) {
    world.act(Action::UpdatePage {
        tab: tab.clone(),
        update: PageUpdate {
            hidden_by_extension: Some(true),
            hiding_extension: Some(extension.into()),
            ..PageUpdate::default()
        },
    });
}

fn saved_row(state: &BrowserState, tab: &TabId) -> serde_json::Value {
    let doc = state.to_session_value();
    let rows = doc["tabs"].clone();
    let found = match rows {
        serde_json::Value::Array(rows) => rows
            .into_iter()
            .find(|row| row["id"] == serde_json::json!(tab.as_str())),
        serde_json::Value::Object(rows) => rows.get(tab.as_str()).cloned(),
        _ => None,
    };
    found.expect("the tab is saved")
}

#[test]
fn the_hiding_extension_is_saved_with_the_tab_and_cleared_when_it_is_shown() {
    let mut world = World::new();
    let (_, tabs) = window_with(&mut world, &["https://a.test/", "https://b.test/"]);
    assert!(
        saved_row(&world.state, &tabs[0])
            .get("hidingExtension")
            .is_none()
    );
    hide_for(&mut world, &tabs[0], "stg");
    assert_eq!(
        world.state.tabs[&tabs[0]].hiding_extension.as_deref(),
        Some("stg")
    );
    assert_eq!(
        saved_row(&world.state, &tabs[0])["hidingExtension"],
        serde_json::json!("stg")
    );
    hide(&mut world, &tabs[0], false);
    assert_eq!(world.state.tabs[&tabs[0]].hiding_extension, None);
    assert!(
        saved_row(&world.state, &tabs[0])
            .get("hidingExtension")
            .is_none()
    );
    hide(&mut world, &tabs[0], true);
    assert_eq!(
        world.state.tabs[&tabs[0]].hiding_extension, None,
        "a hide report without an extension (an older engine) saves none"
    );
}

#[test]
fn a_saved_hidden_tab_comes_back_hidden_and_waiting_for_its_extension() {
    let mut world = World::new();
    let (window, tabs) = window_with(&mut world, &["https://a.test/", "https://b.test/"]);
    hide_for(&mut world, &tabs[0], "stg");
    let back = reloaded(&world.state, T0);
    let hidden = &back.tabs[&tabs[0]];
    assert!(hidden.live.hidden_by_extension);
    assert!(hidden.live.awaiting_rehide);
    assert!(!hidden.listed());
    assert_eq!(hidden.hiding_extension.as_deref(), Some("stg"));
    assert_eq!(back.hidden_tabs_in(window.as_str()), vec![tabs[0].clone()]);
    let shown = &back.tabs[&tabs[1]];
    assert!(shown.listed() && !shown.live.awaiting_rehide);
    assert_eq!(
        saved_row(&back, &tabs[0])["hidingExtension"],
        serde_json::json!("stg"),
        "it is saved again as it was"
    );
}

fn loaded_with_saved_rows(
    state: &BrowserState,
    edit: impl Fn(&mut serde_json::Map<String, serde_json::Value>),
) -> BrowserState {
    let serde_json::Value::Object(mut doc) = state.to_session_value() else {
        panic!("a session is an object");
    };
    match doc.get_mut("tabs") {
        Some(serde_json::Value::Array(rows)) => rows
            .iter_mut()
            .filter_map(serde_json::Value::as_object_mut)
            .for_each(&edit),
        Some(serde_json::Value::Object(rows)) => rows
            .values_mut()
            .filter_map(serde_json::Value::as_object_mut)
            .for_each(&edit),
        _ => panic!("the session saves its tabs"),
    }
    let (data, dropped) = session_from_doc(doc, LoadOptions::default());
    assert_eq!(dropped, 0);
    BrowserState::from_session(data, T0)
}

#[test]
fn an_older_session_without_the_field_loads_every_tab_shown() {
    let mut world = World::new();
    let (_, tabs) = window_with(&mut world, &["https://a.test/", "https://b.test/"]);
    hide_for(&mut world, &tabs[0], "stg");
    let back = loaded_with_saved_rows(&world.state, |row| {
        row.remove("hidingExtension");
    });
    assert!(tabs.iter().all(|t| back.tabs[t].listed()));
    assert!(tabs.iter().all(|t| !back.tabs[t].live.awaiting_rehide));
}

#[test]
fn a_blank_or_malformed_saved_extension_id_loads_shown() {
    for saved in [serde_json::json!("  "), serde_json::json!(7)] {
        let mut world = World::new();
        let (_, tabs) = window_with(&mut world, &["https://a.test/", "https://b.test/"]);
        hide_for(&mut world, &tabs[0], "stg");
        let back = loaded_with_saved_rows(&world.state, |row| {
            if row.contains_key("hidingExtension") {
                row.insert("hidingExtension".into(), saved.clone());
            }
        });
        assert!(back.tabs[&tabs[0]].listed(), "{saved}");
        assert_eq!(back.tabs[&tabs[0]].hiding_extension, None);
    }
}

#[test]
fn a_hidden_active_tab_is_never_restored_on_screen_the_nearest_visible_tab_is() {
    let mut world = World::new();
    let (window, tabs) = window_with(
        &mut world,
        &[
            "https://a.test/",
            "https://b.test/",
            "https://c.test/",
            "https://d.test/",
            "https://e.test/",
        ],
    );
    world.act(Action::ActivateTab {
        tab: tabs[2].clone(),
    });
    hide_for(&mut world, &tabs[2], "stg");
    hide_for(&mut world, &tabs[3], "stg");
    assert_eq!(
        world.active(&window),
        tabs[2],
        "the hidden tab was on screen at quit"
    );
    let back = reloaded(&world.state, T0);
    let active = back.active_tab(window.as_str()).map(|t| t.id.clone());
    assert_eq!(active, Some(tabs[1].clone()), "the nearest visible tab");
    assert!(back.tabs[&tabs[2]].live.hidden_by_extension);
    world.act(Action::UpdatePage {
        tab: tabs[1].clone(),
        update: PageUpdate {
            hidden_by_extension: Some(true),
            hiding_extension: Some("stg".into()),
            ..PageUpdate::default()
        },
    });
    let back = reloaded(&world.state, T0);
    let active = back.active_tab(window.as_str()).map(|t| t.id.clone());
    assert_eq!(
        active,
        Some(tabs[4].clone()),
        "on a tie the tab after wins, past hidden ones"
    );
}

#[test]
fn a_window_whose_tabs_were_all_hidden_comes_back_with_a_new_tab() {
    let mut world = World::new();
    let (window, tabs) = window_with(&mut world, &["https://a.test/", "https://b.test/"]);
    hide_for(&mut world, &tabs[0], "stg");
    hide_for(&mut world, &tabs[1], "stg");
    let back = reloaded(&world.state, T0);
    assert!(back.windows.contains_key(&window), "the window stays");
    let active = back.active_tab(window.as_str()).expect("an active tab");
    assert!(active.listed());
    assert!(active.url.is_empty(), "a new tab opens");
    assert!(tabs.iter().all(|t| back.tabs[t].live.hidden_by_extension));
}

#[test]
fn pinned_tabs_and_panes_beside_the_shown_tab_come_back_shown() {
    let mut world = World::new();
    let (window, tabs) = window_with(
        &mut world,
        &[
            "https://pin.test/",
            "https://left.test/",
            "https://right.test/",
            "https://off.test/",
        ],
    );
    world.act(Action::SetPin {
        tab: tabs[0].clone(),
        pin: Some(TabPin::Row),
    });
    world.act(Action::SplitTabs {
        tabs: vec![tabs[1].clone(), tabs[2].clone()],
        orientation: Orientation::Vertical,
    });
    world.act(Action::ActivateTab {
        tab: tabs[1].clone(),
    });
    for tab in [&tabs[0], &tabs[2], &tabs[3]] {
        hide_for(&mut world, tab, "stg");
    }
    let back = reloaded(&world.state, T0);
    assert_eq!(
        back.active_tab(window.as_str()).map(|t| t.id.clone()),
        Some(tabs[1].clone())
    );
    for shown in [&tabs[0], &tabs[2]] {
        let t = &back.tabs[shown];
        assert!(t.listed(), "{shown} is shown");
        assert_eq!(t.hiding_extension, None);
    }
    assert!(back.tabs[&tabs[3]].live.hidden_by_extension);
}
