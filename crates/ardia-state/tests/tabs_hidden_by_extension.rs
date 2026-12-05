mod common;

use ardia_state::actions::{Action, PageUpdate};
use ardia_state::ids::{TabId, WindowId};
use ardia_state::settings::{AfterClosingTab, SettingsPatch};
use common::World;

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
