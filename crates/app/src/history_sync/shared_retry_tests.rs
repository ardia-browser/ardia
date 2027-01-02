use super::*;
use engine::{BrowserEngine, EngineError, MockBrowserEngine, mock_gate::HeldKind};
use futures::executor::block_on;
use serde_json::json;
use state::persistence::session::SessionData;
use state::profiles::Profile;
use state::{BrowserStore, ids::IdGen, windows::WindowKind};
use sync::host::MainThread;

fn setup() -> (Arc<AppCoordinator>, Arc<MockBrowserEngine>, [ProfileId; 3]) {
    let mut state = BrowserState::from_session(SessionData::fresh(Default::default()), 0);
    let home = state.profile_order[0].clone();
    let work = ProfileId::new("work");
    let side = ProfileId::new("side");
    for id in [&work, &side] {
        let mut profile = Profile::new(id.clone(), "Work", theme::ProfileColor::Blue, 0);
        if id == &side {
            profile.data_id = Some(work.to_string());
        }
        Arc::make_mut(&mut state.profiles).insert(id.clone(), Arc::new(profile));
        Arc::make_mut(&mut state.profile_order).push(id.clone());
    }
    let store = Arc::new(BrowserStore::in_memory(
        state,
        IdGen::with_launch("history-retry"),
    ));
    for id in [&work, &side] {
        store
            .dispatch(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: Some(id.clone()),
                url: None,
                frame: None,
            })
            .unwrap();
    }
    let engine = Arc::new(MockBrowserEngine::started());
    engine.set_service_handler("ac_history_query", |dir, _| {
        if dir.ends_with("Default") {
            Ok(json!({"entries":[]}))
        } else {
            Err(EngineError::failed("busy"))
        }
    });
    engine.gate().hold_services(&["ac_history_query"]);
    let app = AppCoordinator::new(
        store,
        engine.clone(),
        crate::coordinator::CoordinatorConfig {
            scratch: true,
            ..Default::default()
        },
    );
    let now = Instant::now();
    app.set_clock(move || now);
    let folder = block_on(engine.load_profile("work")).unwrap();
    {
        let mut bridge = app.bridge.lock();
        bridge
            .profiles
            .insert(home.clone(), engine.default_profile().unwrap());
        bridge.profiles.insert(work.clone(), folder);
        bridge.profiles.alias(side.clone(), folder);
    }
    (app, engine, [home, work, side])
}

fn complete(app: &AppCoordinator, engine: &MockBrowserEngine, expected: &str) {
    let batch = engine.gate().held();
    assert_eq!(batch.len(), 1);
    let HeldKind::Service { profile_dir, .. } = &batch[0].kind else {
        panic!()
    };
    assert_eq!(profile_dir.rsplit(['/', '\\']).next().unwrap(), expected);
    assert!(engine.gate().release(batch[0].id));
    app.poll_parked();
}

#[test]
fn shared_history_failure_skips_to_the_next_folder_and_recovers_once() {
    for late in [false, true] {
        let (app, engine, [home, work, side]) = setup();
        let start = app.clock_now();
        let handle = app.engine_profile(&work).unwrap();
        if late {
            app.bridge.lock().profiles.forget(&side);
        }
        app.load_engine_history();
        complete(&app, &engine, "work");
        if late {
            assert!(!app.bridge.lock().history_loaded.contains_key(&side));
            app.bridge.lock().profiles.alias(side.clone(), handle);
        }
        app.load_engine_history();
        complete(&app, &engine, "Default");
        assert!(app.history_ready(&home));
        assert!(!app.history_ready(&work) && !app.history_ready(&side));

        for (seconds, recovers) in [(5, false), (10, true)] {
            let deadline = start + Duration::from_secs(seconds);
            app.set_clock(move || deadline - Duration::from_millis(1));
            app.load_engine_history();
            assert!(engine.gate().held().is_empty());
            if recovers {
                engine.set_service_handler("ac_history_query", |_, _| Ok(json!({"entries":[]})));
            }
            app.set_clock(move || deadline);
            app.load_engine_history();
            app.load_engine_history();
            complete(&app, &engine, "work");
            app.load_engine_history();
            assert!(engine.gate().held().is_empty());
        }
        assert!(app.history_ready(&side) && app.history_ready(&work));
    }
}

#[test]
fn a_shared_directory_error_does_not_wake_another_owner_or_block_a_reload() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (app, engine, [home, work, side]) = setup();
    app.bridge
        .lock()
        .history_loaded
        .insert(home, HistoryLoadState::Ready);
    let folder = app.engine_profile(&work).unwrap();
    engine.fail_profile_info(folder, Some(EngineError::failed("busy")));
    let wakes = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&wakes);
    app.set_waker(move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    wakes.store(0, Ordering::Relaxed);
    app.load_engine_history();
    assert_eq!(wakes.load(Ordering::Relaxed), 0);
    engine.fail_profile_info(folder, None);
    app.load_engine_history();
    assert!(engine.gate().held().is_empty());
    app.reload_engine_history(&side);
    app.load_engine_history();
    app.reload_engine_history(&work);
    app.load_engine_history();
    complete(&app, &engine, "work");
    engine.set_service_handler("ac_history_query", |_, _| Ok(json!({"entries":[]})));
    app.load_engine_history();
    complete(&app, &engine, "work");
    assert!(app.history_ready(&work) && app.history_ready(&side));
}

#[test]
fn shared_retry_order_preserves_fresh_work_oldest_deadline_and_focus_ties() {
    let (app, engine, [home, work, side]) = setup();
    let start = app.clock_now();
    for now in [4, 5, 6] {
        app.set_clock(move || start + Duration::from_secs(now));
        for alias in [None, Some(4), Some(6)] {
            for other in [None, Some(3), Some(5), Some(6)] {
                let mut bridge = app.bridge.lock();
                bridge.history_loaded.clear();
                for (profile, deadline) in [(&work, Some(5)), (&side, alias), (&home, other)] {
                    if let Some(at) = deadline {
                        bridge.history_loaded.insert(
                            profile.clone(),
                            HistoryLoadState::RetryAt(start + Duration::from_secs(at)),
                        );
                    }
                }
                drop(bridge);
                app.load_engine_history();
                let shared = 5.max(alias.unwrap_or_default());
                if other.is_none_or(|at| at < shared && at <= now) {
                    complete(&app, &engine, "Default");
                } else if shared <= now {
                    complete(&app, &engine, "work");
                } else {
                    assert!(engine.gate().held().is_empty());
                }
            }
        }
    }
}

#[test]
fn a_retry_survives_the_requester_leaving_but_not_folder_invalidation() {
    let (app, engine, [home, work, side]) = setup();
    app.bridge
        .lock()
        .history_loaded
        .insert(home, HistoryLoadState::Ready);
    app.load_engine_history();
    let requester = {
        let bridge = app.bridge.lock();
        [work, side]
            .into_iter()
            .find(|id| {
                matches!(
                    bridge.history_loaded.get(id),
                    Some(HistoryLoadState::Pending(_))
                )
            })
            .unwrap()
    };
    complete(&app, &engine, "work");
    app.forget_profile_binding(&requester);
    app.load_engine_history();
    assert!(engine.gate().held().is_empty());
    app.invalidate_engine_history();
    app.load_engine_history();
    complete(&app, &engine, "work");
}

#[test]
fn a_folder_failure_preserves_an_alias_copy_and_its_deletions() {
    let (app, engine, [home, work, side]) = setup();
    let ticket = Arc::new(());
    {
        let mut bridge = app.bridge.lock();
        bridge.history_loaded.insert(home, HistoryLoadState::Ready);
        bridge.history_loaded.insert(
            side.clone(),
            HistoryLoadState::Carrying {
                ticket: ticket.clone(),
                deleted: Forgotten {
                    pages: HashSet::from(["https://deleted.example/".into()]),
                    ..Default::default()
                },
            },
        );
    }
    app.load_engine_history();
    complete(&app, &engine, "work");
    app.load_engine_history();
    assert!(engine.gate().held().is_empty());
    let mut bridge = app.bridge.lock();
    assert!(matches!(
        bridge.history_loaded.get(&work),
        Some(HistoryLoadState::RetryAt(_))
    ));
    let deleted = bridge
        .history_loaded
        .get_mut(&side)
        .unwrap()
        .take_deletions(&ticket)
        .unwrap();
    assert!(deleted.pages.contains("https://deleted.example/"));
}

#[test]
fn no_schedule_repeats_a_failed_folder_before_its_deadline() {
    #[derive(Clone, Copy, Debug)]
    enum Step {
        Load,
        Fail,
        ToggleAlias,
        Reload,
        Advance(u64),
    }
    use Step::*;
    const STEPS: [Step; 6] = [Load, Fail, ToggleAlias, Reload, Advance(1), Advance(5)];
    const DEPTH: u32 = 4;

    let (app, engine, [home, work, side]) = setup();
    let folder = app.engine_profile(&work).unwrap();
    let mut now = app.clock_now();
    for code in 0..STEPS.len().pow(DEPTH) {
        while let Some(held) = engine.gate().held().first() {
            engine.gate().release(held.id);
            app.poll_parked();
        }
        {
            let mut bridge = app.bridge.lock();
            bridge.history_loaded.clear();
            bridge
                .history_loaded
                .insert(home.clone(), HistoryLoadState::Ready);
            bridge.profiles.alias(side.clone(), folder);
        }
        let mut code = code;
        let mut trace = vec![Load, Fail];
        for _ in 0..DEPTH {
            trace.push(STEPS[code % STEPS.len()]);
            code /= STEPS.len();
        }
        trace.extend([Load, Fail, Load]);
        let mut blocked_until = None;
        for step in &trace {
            let held = engine.gate().held();
            assert!(held.len() <= 1, "{trace:?}");
            match step {
                Load => {
                    app.load_engine_history();
                    let due = blocked_until.is_none_or(|at| now >= at);
                    assert_eq!(
                        engine.gate().held().len(),
                        usize::from(due || !held.is_empty()),
                        "{trace:?}"
                    );
                }
                Fail => {
                    if let Some(held) = held.first() {
                        let owned = app
                            .bridge
                            .lock()
                            .history_loaded
                            .values()
                            .any(|load| matches!(load, HistoryLoadState::Pending(_)));
                        assert!(engine.gate().release(held.id));
                        app.poll_parked();
                        if owned {
                            blocked_until = Some(now + Duration::from_secs(5));
                        }
                    }
                }
                ToggleAlias => {
                    if app.engine_profile(&side).is_some() {
                        app.forget_profile_binding(&side);
                    } else {
                        app.bridge.lock().profiles.alias(side.clone(), folder);
                    }
                }
                Reload => {
                    app.reload_engine_history(&side);
                    blocked_until = None;
                }
                Advance(seconds) => {
                    now += Duration::from_secs(*seconds);
                    let reading = now;
                    app.set_clock(move || reading);
                }
            }
        }
    }
}
