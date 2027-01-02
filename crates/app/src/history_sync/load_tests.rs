use super::*;
use engine::mock_gate::HeldKind;
use engine::{BrowserEngine, MockBrowserEngine};
use futures::executor::block_on;
use serde_json::json;
use state::persistence::session::SessionData;
use state::profiles::Profile;
use state::windows::{BrowserWindow, WindowKind};
use state::{BrowserStore, WindowId, ids::IdGen};
use sync::host::MainThread;

fn setup(shared: bool) -> (Arc<AppCoordinator>, Arc<MockBrowserEngine>, [ProfileId; 3]) {
    let mut state = BrowserState::from_session(SessionData::fresh(Default::default()), 0);
    let home = state.profile_order[0].clone();
    let work = ProfileId::new("work");
    let side = ProfileId::new("side");
    for id in [&work, &side] {
        let mut profile = Profile::new(id.clone(), "Work", theme::ProfileColor::Blue, 0);
        if shared && id == &side {
            profile.data_id = Some(work.to_string());
        }
        Arc::make_mut(&mut state.profiles).insert(id.clone(), Arc::new(profile));
        Arc::make_mut(&mut state.profile_order).push(id.clone());
        let window = WindowId::new(id.as_str());
        Arc::make_mut(&mut state.windows).insert(
            window.clone(),
            Arc::new(BrowserWindow::new(
                window.clone(),
                WindowKind::Main,
                id.clone(),
                0,
            )),
        );
        Arc::make_mut(&mut state.window_order).push(window.clone());
        Arc::make_mut(&mut state.focus_order).insert(0, window);
    }
    let engine = Arc::new(MockBrowserEngine::started());
    engine.set_service_handler("ac_history_query", |_, _| {
        Ok(json!({"entries":[{"u":"https://old.example/","v":[1]}]}))
    });
    engine.gate().hold_services(&["ac_history_query"]);
    let store = Arc::new(BrowserStore::in_memory(
        state,
        IdGen::with_launch("history-loads"),
    ));
    let app = AppCoordinator::new(store, engine.clone(), Default::default());
    let folders = app.store.snapshot();
    for profile in [&home, &work, &side] {
        let folder = folders.engine_profile(profile);
        let handle = if folder.is_empty() {
            engine.default_profile().unwrap()
        } else {
            block_on(engine.load_profile(&folder)).unwrap()
        };
        app.bridge.lock().profiles.insert(profile.clone(), handle);
    }
    (app, engine, [home, work, side])
}

fn only_query(engine: &MockBrowserEngine, folder: &str) -> u64 {
    let held = engine.gate().held();
    assert_eq!(held.len(), 1, "{held:?}");
    assert!(
        matches!(&held[0].kind, HeldKind::Service { profile_dir, .. } if profile_dir.ends_with(folder)),
        "{held:?}"
    );
    held[0].id
}

#[test]
fn each_result_advances_from_focused_to_shown_to_background() {
    for cancel in [false, true] {
        let (app, engine, [home, work, side]) = setup(false);
        app.load_engine_history();
        app.load_engine_history();
        let first = only_query(&engine, "side");
        if cancel {
            assert!(engine.gate().cancel(first));
        } else {
            assert!(engine.gate().release(first));
        }
        app.poll_parked();
        assert_eq!(app.history_ready(&side), !cancel);
        assert!(engine.gate().release(only_query(&engine, "work")));
        app.poll_parked();
        assert!(app.history_ready(&work));
        assert!(engine.gate().release(only_query(&engine, "Default")));
        app.poll_parked();
        assert!(app.history_ready(&home));
        assert!(engine.gate().held().is_empty());
    }
}

#[test]
fn a_shared_folder_loads_once_even_across_reload_and_late_binding() {
    for late in [false, true] {
        for invalidate in [false, true] {
            let (app, engine, [home, work, side]) = setup(true);
            let handle = app.engine_profile(&work).unwrap();
            if late {
                app.bridge.lock().profiles.forget(&work);
            }
            app.load_engine_history();
            let first = only_query(&engine, "work");
            if invalidate {
                app.reload_engine_history(&work);
                app.load_engine_history();
                assert_eq!(only_query(&engine, "work"), first);
                engine.set_service_handler("ac_history_query", |_, _| {
                    Ok(json!({"entries":[{"u":"https://new.example/","v":[2]}]}))
                });
                assert!(engine.gate().release(first));
                app.poll_parked();
                assert!(!app.history_ready(&side));
            }
            assert!(engine.gate().release(only_query(&engine, "work")));
            app.poll_parked();
            assert!(app.history_ready(&side));
            if late {
                app.bridge.lock().profiles.alias(work.clone(), handle);
                app.load_engine_history();
            }
            assert!(app.history_ready(&work));
            assert!(engine.gate().release(only_query(&engine, "Default")));
            app.poll_parked();
            assert!(engine.gate().held().is_empty());
            let state = app.store.snapshot();
            let history = state.history_of(&work).unwrap();
            assert_eq!(history.get("https://old.example/").is_none(), invalidate);
            assert_eq!(history.get("https://new.example/").is_some(), invalidate);
            app.reload_engine_history(&work);
            assert!(!app.history_ready(&work) && !app.history_ready(&side));
            assert!(app.history_ready(&home));
            app.load_engine_history();
            assert!(engine.gate().release(only_query(&engine, "work")));
            app.poll_parked();
            assert!(app.history_ready(&work) && app.history_ready(&side));
            app.load_engine_history();
            assert!(engine.gate().held().is_empty());
        }
    }
}

#[test]
fn reload_preserves_only_carries_in_a_shared_folder() {
    let (app, _, [_, work, side]) = setup(true);
    let later = app.clock_now() + Duration::from_secs(5);
    for a in 0..5 {
        for b in 0..5 {
            let mut bridge = app.bridge.lock();
            bridge.history_loaded.clear();
            for (id, kind) in [(&work, a), (&side, b)] {
                let ticket = Arc::new(());
                let load = match kind {
                    0 => continue,
                    1 => HistoryLoadState::Pending(ticket),
                    2 => HistoryLoadState::Ready,
                    3 => HistoryLoadState::RetryAt(later),
                    _ => HistoryLoadState::Carrying {
                        ticket,
                        deleted: Forgotten::default(),
                    },
                };
                bridge.history_loaded.insert(id.clone(), load);
            }
            drop(bridge);
            app.reload_engine_history(&work);
            let bridge = app.bridge.lock();
            for (id, kind) in [(&work, a), (&side, b)] {
                assert_eq!(bridge.history_loaded.contains_key(id), kind == 4);
            }
        }
    }
}

#[test]
fn a_failed_folder_waits_for_its_retry_before_either_alias_queries_again() {
    let (app, engine, [home, work, side]) = setup(true);
    let now = Instant::now();
    app.set_clock(move || now);
    app.load_engine_history();
    assert!(engine.gate().cancel(only_query(&engine, "work")));
    app.poll_parked();
    assert!(engine.gate().release(only_query(&engine, "Default")));
    app.poll_parked();
    app.load_engine_history();
    assert!(engine.gate().held().is_empty());
    assert!(app.history_ready(&home));
    assert!(!app.history_ready(&work) && !app.history_ready(&side));
    app.set_clock(move || now + Duration::from_secs(5));
    app.load_engine_history();
    assert!(engine.gate().release(only_query(&engine, "work")));
    app.poll_parked();
    assert!(app.history_ready(&work) && app.history_ready(&side));
    assert!(engine.gate().held().is_empty());
}

#[test]
fn a_reload_during_decode_waits_for_the_worker_and_discards_its_rows() {
    use futures::task::LocalSpawnExt;

    let (app, engine, [home, work, side]) = setup(true);
    let mut pool = futures::executor::LocalPool::new();
    let spawner = pool.spawner();
    app.attach_spawner(move |task| spawner.spawn_local(task).unwrap());
    let (resume, held) = std::sync::mpsc::channel();
    HELD_WORK.set(Some(held));
    app.load_engine_history();
    assert!(engine.gate().release(only_query(&engine, "work")));
    pool.run_until_stalled();
    assert!(HELD_WORK.take().is_none());
    app.reload_engine_history(&work);
    app.load_engine_history();
    assert!(engine.gate().held().is_empty());
    engine.set_service_handler("ac_history_query", |_, _| Ok(json!({"entries":[]})));
    engine.gate().stop_holding();
    resume.send(()).unwrap();
    pool.run();
    assert!(app.history_ready(&work) && app.history_ready(&side) && app.history_ready(&home));
    assert!(
        app.store
            .snapshot()
            .history_of(&work)
            .is_none_or(|h| h.is_empty())
    );
}

#[test]
fn visibility_is_checked_between_queries_and_shutdown_stops_the_queue() {
    let (app, engine, [home, work, _]) = setup(false);
    app.load_engine_history();
    app.held_windows.lock().insert(WindowId::new(work.as_str()));
    assert!(engine.gate().release(only_query(&engine, "side")));
    app.poll_parked();
    let next = only_query(&engine, "Default");
    app.shutting_down
        .store(true, std::sync::atomic::Ordering::Release);
    assert!(engine.gate().release(next));
    app.poll_parked();
    assert!(!app.history_ready(&home));
    assert!(engine.gate().held().is_empty());
}

#[test]
fn shown_profiles_follow_focus_recency_even_with_multiple_windows() {
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let (app, engine, profiles) = setup(false);
        for i in order {
            app.store
                .dispatch(Action::OpenWindow {
                    kind: WindowKind::Main,
                    profile: Some(profiles[i].clone()),
                    url: None,
                    frame: None,
                })
                .unwrap();
        }
        app.load_engine_history();
        for i in order.into_iter().rev() {
            assert!(
                engine
                    .gate()
                    .release(only_query(&engine, ["Default", "work", "side"][i]))
            );
            app.poll_parked();
        }
        assert!(engine.gate().held().is_empty());
    }
}

#[test]
fn unavailable_directory_backs_off_without_blocking_other_folders() {
    for shared in [false, true] {
        let (app, engine, [home, work, side]) = setup(shared);
        let now = Instant::now();
        app.set_clock(move || now);
        let handle = app.engine_profile(&side).unwrap();
        engine.fail_profile_info(handle, Some(engine::EngineError::failed("busy")));
        app.load_engine_history();
        engine.fail_profile_info(handle, None);
        if !shared {
            assert!(engine.gate().release(only_query(&engine, "work")));
            app.poll_parked();
        }
        assert!(engine.gate().release(only_query(&engine, "Default")));
        app.poll_parked();
        app.load_engine_history();
        assert!(app.history_ready(&home));
        assert!(engine.gate().held().is_empty());
        app.set_clock(move || now + Duration::from_secs(5));
        app.load_engine_history();
        assert!(
            engine
                .gate()
                .release(only_query(&engine, if shared { "work" } else { "side" }))
        );
        app.poll_parked();
        assert!(app.history_ready(&side) && app.history_ready(&work));
        assert!(engine.gate().held().is_empty());
    }
}

#[test]
fn forgetting_a_binding_waits_for_its_outstanding_query() {
    let (app, engine, [_, _, side]) = setup(false);
    app.load_engine_history();
    let first = only_query(&engine, "side");
    app.forget_profile_binding(&side);
    app.load_engine_history();
    assert_eq!(only_query(&engine, "side"), first);
    assert!(engine.gate().release(first));
    app.poll_parked();
    assert!(!app.history_ready(&side));
    only_query(&engine, "work");
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Pump,
    Reload(usize),
    Complete,
    Cancel,
    DirectoryBusy,
}

#[test]
fn every_four_step_history_schedule() {
    use Step::*;
    let steps = [Pump, Reload(0), Reload(1), Complete, Cancel, DirectoryBusy];
    for a in steps {
        for b in steps {
            for c in steps {
                for d in steps {
                    check_schedule([a, b, c, d]);
                }
            }
        }
    }
}

fn check_schedule(trace: [Step; 4]) {
    #[derive(Clone, Copy, PartialEq)]
    enum Folder {
        Waiting,
        Loading,
        Ready,
        Deferred,
    }

    use Folder::*;
    let (app, engine, [home, work, side]) = setup(true);
    let profiles = [&work, &home];
    let folders = ["work", "Default"];
    let now = Instant::now();
    app.set_clock(move || now);
    let mut states = [Waiting; 2];
    let mut active: Option<(usize, u64)> = None;
    for step in trace {
        let mut busy = None;
        match step {
            Step::Reload(i) => {
                app.reload_engine_history(profiles[i]);
                states[i] = Waiting;
            }
            Step::Complete | Step::Cancel => {
                if let Some((i, id)) = active.take() {
                    let success = matches!(step, Step::Complete);
                    if success {
                        assert!(engine.gate().release(id));
                    } else {
                        assert!(engine.gate().cancel(id));
                    }
                    if states[i] == Loading {
                        states[i] = if success { Ready } else { Deferred };
                    }
                    app.poll_parked();
                }
            }
            Step::DirectoryBusy => {
                if active.is_none()
                    && let Some(i) = states.iter().position(|s| *s == Waiting)
                {
                    let handle = app.engine_profile(profiles[i]).unwrap();
                    engine.fail_profile_info(handle, Some(engine::EngineError::failed("busy")));
                    busy = Some(handle);
                    states[i] = Deferred;
                }
            }
            Step::Pump => {}
        }
        app.load_engine_history();
        if let Some(handle) = busy {
            engine.fail_profile_info(handle, None);
        }
        if let Some((i, id)) = active {
            assert_eq!(only_query(&engine, folders[i]), id, "{trace:?}");
        } else if let Some(i) = states.iter().position(|s| *s == Waiting) {
            active = Some((i, only_query(&engine, folders[i])));
            states[i] = Loading;
        } else {
            assert!(engine.gate().held().is_empty(), "{trace:?}");
        }
        for (i, profile) in profiles.iter().enumerate() {
            assert_eq!(app.history_ready(profile), states[i] == Ready, "{trace:?}");
        }
        assert_eq!(
            app.history_ready(&side),
            app.history_ready(&work),
            "{trace:?}"
        );
    }

    app.set_clock(move || now + Duration::from_secs(5));
    app.load_engine_history();
    for _ in 0..3 {
        let held = engine.gate().held();
        if held.is_empty() {
            break;
        }
        assert_eq!(held.len(), 1, "{trace:?}");
        assert!(engine.gate().release(held[0].id));
        app.poll_parked();
    }
    assert!(engine.gate().held().is_empty(), "{trace:?}");
    assert!(
        [home, work, side].iter().all(|id| app.history_ready(id)),
        "{trace:?}"
    );
}
