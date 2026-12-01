use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_app::coordinator::{AppCoordinator, CoordinatorConfig};
use ardia_engine::{BrowserEngine, MockBrowserEngine};
use ardia_state::persistence::session::LoadOptions;
use ardia_state::{BrowserStore, DataDir};

#[test]
fn nothing_reaches_the_profile_after_the_drain() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
    let store = Arc::new(store);
    let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
    let app = AppCoordinator::new(store.clone(), engine, CoordinatorConfig::default());
    app.start();
    let session = dir.path().join("session.json");
    let started = Instant::now();
    assert!(
        ardia_app::boot::drain_profile_writers(&app),
        "an idle store drains in time"
    );
    assert!(started.elapsed() < ardia_app::boot::QUIT_DRAIN.total);
    assert!(store.is_shut_down());
    assert!(ardia_app::updater::retries_stopped());
    let before = std::fs::read(&session).ok();
    let saves = store.saves();
    app.queue_urls(vec!["https://after-the-drain.example/".into()]);
    app.pump();
    let _ = store.flush(Duration::from_millis(500));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(store.saves(), saves, "a save ran after the drain");
    assert_eq!(
        std::fs::read(&session).ok(),
        before,
        "the session file changed after the drain"
    );
}

#[test]
fn a_change_queued_just_before_quitting_is_on_disk_after_the_drain() {
    let dir = tempfile::tempdir().unwrap();
    let url = "https://queued-at-quit.example/";
    {
        let (store, _) =
            BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
        let store = Arc::new(store);
        let engine: Arc<dyn BrowserEngine> = Arc::new(MockBrowserEngine::started());
        let app = AppCoordinator::new(store.clone(), engine, CoordinatorConfig::default());
        app.start();
        let window = store
            .dispatch(ardia_state::actions::Action::OpenWindow {
                kind: ardia_state::windows::WindowKind::Main,
                profile: None,
                url: None,
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        store
            .dispatch(ardia_state::actions::Action::NewTab {
                window,
                tab: ardia_state::actions::NewTab {
                    url: Some(url.into()),
                    ..ardia_state::actions::NewTab::default()
                },
            })
            .unwrap();
        assert!(ardia_app::boot::drain_profile_writers(&app));
    }
    let saved = std::fs::read_to_string(dir.path().join("session.json")).unwrap();
    assert!(
        saved.contains(url),
        "the change queued before the quit was lost"
    );
    let (reopened, report) =
        BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
    assert!(
        format!("{:?}", reopened.snapshot()).contains(url),
        "the reopened session doesn't have the change: {report:?}"
    );
}

#[test]
fn a_drain_that_misses_its_deadline_ends_the_app_while_the_engine_still_holds_the_profile() {
    let mut ended = None;
    ardia_app::boot::end_if_undrained(false, |code| ended = Some(code));
    assert_eq!(ended, Some(ardia_app::boot::DRAIN_TIMEOUT_EXIT));
    let mut kept_running = None;
    ardia_app::boot::end_if_undrained(true, |code| kept_running = Some(code));
    assert_eq!(kept_running, None);
}

#[test]
fn both_drains_fit_inside_chromiums_own_shutdown_watchdogs() {
    use ardia_app::boot::{QUIT_DRAIN, SESSION_END_DRAIN, TELEMETRY_SNAPSHOT_WAIT};
    assert_eq!(QUIT_DRAIN.total, Duration::from_secs(10));
    assert_eq!(SESSION_END_DRAIN.total, Duration::from_secs(8));
    assert!(
        QUIT_DRAIN.total < Duration::from_secs(15),
        "Chromium's release watchdog is 15 s"
    );
    assert!(
        SESSION_END_DRAIN.total < Duration::from_secs(10),
        "EndSession's watchdog is 10 s"
    );
    assert!(TELEMETRY_SNAPSHOT_WAIT * 4 <= SESSION_END_DRAIN.total);
    assert_ne!(
        SESSION_END_DRAIN.started_counter,
        QUIT_DRAIN.started_counter
    );
    assert_ne!(
        SESSION_END_DRAIN.finished_counter,
        QUIT_DRAIN.finished_counter
    );
}

#[test]
fn session_end_drain_defers_profile_delete_to_next_launch_via_orphaned_data() {
    let dir = tempfile::tempdir().unwrap();
    let folder = {
        let (store, _) =
            BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
        let store = Arc::new(store);
        let mock = Arc::new(MockBrowserEngine::started());
        let engine: Arc<dyn BrowserEngine> = mock.clone();
        let app = AppCoordinator::new(store, engine, CoordinatorConfig::default());
        app.start();
        let work = app
            .dispatch_action(ardia_state::actions::Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .expect("work profile");
        app.dispatch_action(ardia_state::actions::Action::OpenWindow {
            kind: ardia_state::windows::WindowKind::Main,
            profile: Some(work.clone()),
            url: Some("https://work.example/".into()),
            frame: None,
        })
        .unwrap();
        for _ in 0..8 {
            if app.pump().rounds == 0 {
                break;
            }
        }
        let engine_profile = app.engine_profile(&work).expect("work loaded");
        let raw = app.store().snapshot().engine_profile(&work);
        let folder = format!("Profile {raw}");
        let creator = Arc::clone(&mock);
        let held = app
            .reserve_hidden(
                engine_profile,
                ardia_app::hidden_windows::Purpose::Offscreen,
                || {
                    creator
                        .create_window(ardia_engine::Rect::new(0.0, 0.0, 640.0, 400.0))
                        .ok()
                },
                |_| true,
            )
            .expect("a hidden window");

        app.dispatch_action(ardia_state::actions::Action::DeleteProfile { profile: work })
            .unwrap();
        for _ in 0..8 {
            if app.pump().rounds == 0 {
                break;
            }
        }
        assert!(
            mock.profile_info(engine_profile).is_ok(),
            "deleting a space while an offscreen window owns its profile defers deletion"
        );

        assert!(ardia_app::boot::drain_profile_writers_within(
            &app,
            ardia_app::boot::SESSION_END_DRAIN
        ));
        assert!(
            mock.profile_info(engine_profile).is_ok(),
            "session-end drain must not call delete_profile during Chromium shutdown"
        );
        drop(held);
        folder
    };

    let (reopened, _) =
        BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
    let reopened = Arc::new(reopened);
    let user_data = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(user_data.path().join(&folder)).unwrap();
    let found = ardia_app::idle_profiles::existing_orphaned_profile_folders(
        &reopened.snapshot(),
        user_data.path(),
    );
    assert_eq!(
        found,
        vec![folder.clone()],
        "relaunching after session end must find the persisted orphaned profile folder on disk"
    );

    let mock = Arc::new(MockBrowserEngine::started());
    let loaded = futures::executor::block_on(mock.load_profile(&folder)).expect("loaded");
    let engine: Arc<dyn BrowserEngine> = mock.clone();
    let app = AppCoordinator::new(reopened, engine, CoordinatorConfig::default());
    app.start();
    app.delete_orphaned_profile_folders(found);
    for _ in 0..8 {
        app.poll_parked();
        if app.pump().rounds == 0 && app.poll_parked() == 0 {
            break;
        }
    }
    assert!(
        mock.profile_info(loaded).is_err(),
        "next launch must delete leftover orphaned profile data during normal runtime"
    );
}
