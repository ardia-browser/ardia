use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{AppCoordinator, SharedFolders, SyncEngine, install, shutdown_by};
use state::actions::{Action, NewTab, ProfilePatch};
use state::persistence::{DataDir, session};
use state::{BrowserState, BrowserStore, IdGen};
use sync::keys::FileKeyStore;

fn prepared(data: &std::path::Path, store: &Arc<BrowserStore>) -> Arc<SyncEngine> {
    let engine = SyncEngine::with_parts(
        data,
        true,
        store.clone(),
        None,
        Box::new(FileKeyStore::new(data)),
        Arc::new(sync::vault::PlainFolders),
        "test".into(),
        Default::default(),
    );
    engine.prepare();
    engine
}

#[derive(Debug, Clone, Copy)]
enum CloseAt {
    BeforePrepare,
    BeforeInstall,
    AfterInstall,
    QuitBeforeInstall,
    QuitAfterInstall,
}

#[test]
fn a_manual_close_survives_every_startup_boundary_and_the_next_sync() {
    use CloseAt::*;
    let _scope = crate::control_scope::ControlScope::isolated();
    let mut returned = Vec::new();
    for at in [
        AfterInstall,
        BeforePrepare,
        BeforeInstall,
        QuitBeforeInstall,
        QuitAfterInstall,
    ] {
        let data = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let dir = data.path();
        let store = Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch("old")));
        let profile = store.snapshot().last_active_profile();
        let window = store
            .dispatch(Action::OpenWindow {
                kind: state::windows::WindowKind::Main,
                profile: Some(profile.clone()),
                url: Some("https://keep.example/".into()),
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        let open = |url: &str| {
            store
                .dispatch(Action::NewTab {
                    window: window.clone(),
                    tab: NewTab {
                        url: Some(url.into()),
                        ..Default::default()
                    },
                })
                .unwrap()
                .tab
                .unwrap()
        };
        let single = open("https://one.example/");
        let duplicate = open("https://one.example/");
        let pin = open("https://pin.example/");
        store
            .dispatch(Action::SetPin {
                tab: pin.clone(),
                pin: Some(state::model::TabPin::Row),
            })
            .unwrap();
        let grouped = open("https://grouped.example/");
        store
            .dispatch(Action::GroupTabs {
                tabs: vec![grouped.clone()],
                name: "Group".into(),
                pinned: false,
            })
            .unwrap();
        let old = prepared(dir, &store);
        old.turn_on(folder.path().to_str().unwrap()).unwrap();
        old.run_cycle_now(false, false);
        store
            .dispatch(Action::UpdateProfile {
                profile: profile.clone(),
                patch: ProfilePatch {
                    sync_tabs: Some(true),
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(old.set_open_tabs_synced(&profile, true));
        for _ in 0..3 {
            old.run_cycle_now(false, false);
        }
        assert!(old.shutdown());
        drop(old);

        let restart = |store: &BrowserStore, launch: &str| {
            std::fs::write(dir.join("session.json"), store.snapshot().session_json()).unwrap();
            let now = store
                .snapshot()
                .closed
                .tabs
                .last()
                .map_or(1_795_000_000_000, |row| row.closed_at + 21 * 86_400_000);
            let loaded = session::load(&DataDir::new(dir), Default::default(), now, |d| {
                BrowserState::hydrate(d, now)
            });
            assert_eq!(loaded.report.dropped_rows, 0);
            Arc::new(BrowserStore::in_memory(
                loaded.value,
                IdGen::with_launch(launch),
            ))
        };
        let store = restart(&store, "update");
        let app = AppCoordinator::new(
            store.clone(),
            Arc::new(engine::MockBrowserEngine::started()),
            crate::CoordinatorConfig {
                data_dir: Some(dir.to_owned()),
                scratch: true,
                ..Default::default()
            },
        );
        let close = || {
            store
                .dispatch(Action::CloseTabs {
                    tabs: vec![pin.clone()],
                    last_closes_window: false,
                })
                .unwrap();
            store
                .dispatch(Action::CloseTabs {
                    tabs: vec![single.clone(), grouped.clone()],
                    last_closes_window: false,
                })
                .unwrap()
        };
        let present = |s: &BrowserStore| {
            let state = s.snapshot();
            assert!(
                state
                    .tabs
                    .values()
                    .any(|t| t.url == "https://keep.example/")
            );
            assert!(state.tabs.contains_key(&duplicate));
            assert!(state.tabs.get(&pin).is_some_and(|t| t.pin.is_some()));
            state
                .tabs
                .values()
                .any(|t| t.pin_key() == single.as_str() || t.pin_key() == grouped.as_str())
        };
        assert!(store.snapshot().tabs.contains_key(&single));
        assert!(store.snapshot().tabs.contains_key(&grouped));
        if matches!(at, QuitBeforeInstall | QuitAfterInstall | BeforePrepare) {
            close();
        }
        if matches!(at, BeforePrepare) {
            store
                .dispatch(Action::ClearRecentlyClosed { window: None })
                .unwrap();
        }
        if !matches!(at, QuitBeforeInstall) {
            let engine = prepared(dir, &store);
            if matches!(at, BeforeInstall) {
                close();
            }
            let shared = SharedFolders::new(dir, true, store.clone(), app.weak());
            install(&app, engine.clone(), shared);
            if matches!(at, AfterInstall) {
                close();
            }
            assert!(!present(&store));
            if !matches!(at, QuitAfterInstall) {
                engine.run_cycle_now(false, false);
                if present(&store) {
                    returned.push((at, "first sync"));
                }
            }
        }
        assert!(shutdown_by(&app, Instant::now() + Duration::from_secs(15)).succeeded);
        let store = restart(&store, "again");
        assert_eq!(
            store.snapshot().closed.tabs.is_empty(),
            matches!(at, BeforePrepare)
        );
        let next = prepared(dir, &store);
        for _ in 0..3 {
            next.run_cycle_now(false, false);
        }
        if present(&store) {
            returned.push((at, "restart"));
        }
        assert!(next.shutdown());
    }
    assert!(returned.is_empty(), "{returned:?}");
}

#[test]
fn startup_only_queues_manual_closes_and_preserves_other_pending_keys_at_quit() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let data = tempfile::tempdir().unwrap();
    let dir = data.path();
    let store = Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch(
        "before",
    )));
    let profile = store.snapshot().last_active_profile();
    let path = dir.join("sync.json");
    let scope = sync::profile_scope("link");
    let mut doc = serde_json::json!({
        "v": 1, "enabled": true, "deviceId": "locked",
        "profiles": {profile.as_str(): {"syncId": "link", "enabled": true}},
        "tabCloses": {&scope: ["earlier"]}, "unknown": true
    });
    std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    store
        .dispatch(Action::UpdateProfile {
            profile: profile.clone(),
            patch: ProfilePatch {
                sync_tabs: Some(true),
                ..Default::default()
            },
        })
        .unwrap();
    let window = store
        .dispatch(Action::OpenWindow {
            kind: state::windows::WindowKind::Main,
            profile: Some(profile),
            url: Some("https://keep.example/".into()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap();
    let open = || {
        store
            .dispatch(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some("https://same.example/".into()),
                    ..Default::default()
                },
            })
            .unwrap()
            .tab
            .unwrap()
    };
    let cleaned = open();
    let closed = open();
    let app = AppCoordinator::new(
        store.clone(),
        Arc::new(engine::MockBrowserEngine::started()),
        crate::CoordinatorConfig {
            data_dir: Some(dir.to_owned()),
            scratch: true,
            ..Default::default()
        },
    );
    store
        .dispatch(Action::CleanUpTabs {
            tabs: vec![cleaned.clone()],
        })
        .unwrap();
    assert!(!store.snapshot().tabs.contains_key(&cleaned));
    assert!(app.bridge.lock().sync_init.choices.is_empty());
    for id in [closed, open()] {
        doc["tabCloses"][&scope]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!(id.as_str()));
        store
            .dispatch(Action::CloseTabs {
                tabs: vec![id],
                last_closes_window: false,
            })
            .unwrap();
    }
    assert!(shutdown_by(&app, Instant::now() + Duration::from_secs(15)).succeeded);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(saved, doc);
}
