use ardia_state::actions::{Action, NewTab, ProfilePatch};
use ardia_state::closed::ClosedEntry;
use ardia_state::ids::IdGen;
use ardia_state::persistence::session::{LoadOptions, SessionData, session_from_doc};
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, BrowserStore, ProfileId};
use serde_json::Value;

fn store() -> BrowserStore {
    BrowserStore::in_memory(
        BrowserState::from_session(
            SessionData::fresh(LoadOptions::default()),
            1_795_000_000_000,
        ),
        IdGen::with_launch("parity"),
    )
}

#[test]
fn a_tab_someone_removed_from_a_shared_folder_goes_to_recently_closed() {
    let store = store();
    let window = store
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(ProfileId::new("default")),
            url: Some("https://a.example/".into()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap();
    let first = store
        .dispatch(Action::NewTab {
            window: window.clone(),
            tab: NewTab {
                url: Some("https://b.example/".into()),
                ..NewTab::default()
            },
        })
        .unwrap()
        .tab
        .unwrap();
    let second = store
        .dispatch(Action::NewTab {
            window: window.clone(),
            tab: NewTab {
                url: Some("https://c.example/".into()),
                ..NewTab::default()
            },
        })
        .unwrap()
        .tab
        .unwrap();
    store
        .dispatch(Action::CloseSyncedTabs {
            tabs: vec![first.clone()],
        })
        .unwrap();
    let state = store.snapshot();
    assert!(state.tab(first.as_str()).is_none());
    let entry = state.newest_closed(Some(&window)).expect("an entry");
    assert!(
        matches!(entry, ClosedEntry::Tab(c) if c.tab_id.as_ref() == Some(&first) && c.closed_elsewhere)
    );
    store
        .dispatch(Action::CloseTabs {
            tabs: vec![second.clone()],
            last_closes_window: false,
        })
        .unwrap();
    let state = store.snapshot();
    let entry = state.newest_closed(Some(&window)).expect("an entry");
    assert!(
        matches!(entry, ClosedEntry::Tab(c) if c.tab_id.as_ref() == Some(&second) && !c.closed_elsewhere)
    );
}

#[test]
fn a_huge_remote_close_keeps_tabs_this_mac_closed_itself() {
    let store = store();
    let window = store
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(ProfileId::new("default")),
            url: Some("https://home.example/".into()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap();
    let mut local = Vec::new();
    for i in 0..50 {
        local.push(
            store
                .dispatch(Action::NewTab {
                    window: window.clone(),
                    tab: NewTab {
                        url: Some(format!("https://local{i}.example/")),
                        ..NewTab::default()
                    },
                })
                .unwrap()
                .tab
                .unwrap(),
        );
    }
    store
        .dispatch(Action::CloseTabs {
            tabs: local,
            last_closes_window: false,
        })
        .unwrap();
    assert_eq!(store.snapshot().closed.tabs.len(), 50);
    let later = store
        .dispatch(Action::NewTab {
            window: window.clone(),
            tab: NewTab {
                url: Some("https://later.example/".into()),
                ..NewTab::default()
            },
        })
        .unwrap()
        .tab
        .unwrap();
    let mut remote = Vec::new();
    for i in 0..60 {
        remote.push(
            store
                .dispatch(Action::NewTab {
                    window: window.clone(),
                    tab: NewTab {
                        url: Some(format!("https://remote{i}.example/")),
                        ..NewTab::default()
                    },
                })
                .unwrap()
                .tab
                .unwrap(),
        );
    }
    store
        .dispatch(Action::CloseTabsClosedElsewhere { tabs: remote })
        .unwrap();
    let urls: std::collections::HashSet<String> = store
        .snapshot()
        .closed
        .tabs
        .iter()
        .map(|c| c.tab.url.clone())
        .collect();
    for i in 0..50 {
        assert!(
            urls.contains(&format!("https://local{i}.example/")),
            "local {i} was pushed out of Recently Closed"
        );
    }
    for i in 0..60 {
        assert!(
            urls.contains(&format!("https://remote{i}.example/")),
            "remote {i} was dropped from the batch"
        );
    }
    store
        .dispatch(Action::CloseTabsClosedElsewhere { tabs: vec![later] })
        .unwrap();
    assert_eq!(store.snapshot().closed.tabs.len(), 111);
}

#[test]
fn going_back_to_a_preset_theme_is_remembered_and_saved_as_null() {
    let store = store();
    let profile = ProfileId::new("default");
    assert!(!store.snapshot().profiles[&profile].theme_cleared);
    store
        .dispatch(Action::UpdateProfile {
            profile: profile.clone(),
            patch: ProfilePatch {
                theme: Some(None),
                ..ProfilePatch::default()
            },
        })
        .unwrap();
    let state = store.snapshot();
    assert!(state.profiles[&profile].theme_cleared);
    let saved = state.to_session_value();
    assert_eq!(
        saved["profiles"]["default"].get("theme"),
        Some(&Value::Null)
    );
    let back = BrowserState::from_session(
        session_from_doc(
            saved.as_object().cloned().unwrap_or_default(),
            LoadOptions::default(),
        )
        .0,
        1,
    );
    assert!(back.profiles[&profile].theme_cleared);
    let untouched = store_value_without_theme();
    assert!(
        !BrowserState::from_session(
            session_from_doc(
                untouched.as_object().cloned().unwrap_or_default(),
                LoadOptions::default()
            )
            .0,
            1
        )
        .profiles[&profile]
            .theme_cleared
    );
}

fn store_value_without_theme() -> Value {
    store().snapshot().to_session_value()
}
