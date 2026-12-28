use super::*;
use engine::{BrowserEngine as _, EngineBackend, TabOffer};
use futures::FutureExt as _;

impl BlockerWorld {
    fn left_without_pages(backend: EngineBackend) -> (Self, EngineProfileId) {
        let (world, id) = Self::blocked_and_idle_on(backend);
        let app = &world.world.app;
        app.dispatch_quietly(Action::UpdateSettings {
            patch: state::settings::SettingsPatch::new().set("newTabOpens", "commandBar"),
            from_sync: false,
        });
        let tabs = app.store().snapshot().tabs.keys().cloned().collect();
        app.dispatch_quietly(Action::CloseTabs {
            tabs,
            last_closes_window: false,
        });
        world.wait("the profile kept a page", || {
            app.bridge.lock().blocker.maybe_lost.contains(&id)
        });
        (world, id)
    }

    fn adopt(&self, profile: EngineProfileId, url: &str) -> EngineTabId {
        let app = &self.world.app;
        let shown = || -> HashSet<EngineTabId> {
            let state = app.store().snapshot();
            (state.tabs.keys())
                .filter_map(|tab| app.engine_tab(tab))
                .collect()
        };
        let before = shown();
        let offer = TabOffer {
            id: format!("offered:{url}"),
            url: url.into(),
            profile_id: Some(profile),
            ..TabOffer::default()
        };
        self.world.engine.offer_tab(offer, profile);
        self.wait("the offered tab never joined", || {
            !shown().is_subset(&before)
        });
        *shown().difference(&before).next().unwrap()
    }

    fn adopt_and_load(&self, profile: EngineProfileId) {
        let tab = self.adopt(profile, "about:blank");
        self.world.engine.load_url(tab, AFTER, false).unwrap();
    }

    fn wait_until_let_go(&self, id: EngineProfileId) {
        self.wait("the page still waits", || {
            !self.world.engine.holds_navigations(id)
                && !self.world.app.bridge.lock().blocker.holds.is_held(id)
        });
    }
}

const BACKENDS: [EngineBackend; 2] = [EngineBackend::Linux, EngineBackend::Windows];

#[test]
fn a_page_the_engine_opened_waits_for_the_blocker_its_profile_lost() {
    for backend in BACKENDS {
        for offered in ["about:blank", "chrome://newtab/"] {
            let (world, id) = BlockerWorld::left_without_pages(backend);
            let engine = &world.world.engine;
            engine.reopen_without_extensions(id);
            engine.defer_component_loads(true);
            let tab = world.adopt(id, offered);
            engine.load_url(tab, AFTER, false).unwrap();
            assert_eq!(world.request(AFTER), Some(true), "{backend:?} {offered}");
            engine.defer_component_loads(false);
            engine.finish_component_loads();
            world.wait("the blocker never came back", || world.has_blocker(id));
            world.wait_until_let_go(id);
        }
    }
}

#[test]
fn a_page_the_engine_opened_beside_a_running_blocker_does_not_load_it_again() {
    let (world, id) = BlockerWorld::left_without_pages(EngineBackend::Linux);
    let engine = &world.world.engine;
    let (asked, looked) = (engine.component_loads_asked(id), world.times_looked_for());
    world.adopt_and_load(id);
    world.wait_until_let_go(id);
    assert_eq!(world.times_looked_for(), looked + 1);
    assert_eq!(engine.component_loads_asked(id), asked);
}

#[test]
fn a_page_the_engine_opened_joins_and_loads_when_the_blocker_cannot_start() {
    for hangs in [false, true] {
        let (world, id) = BlockerWorld::left_without_pages(EngineBackend::Linux);
        let (app, engine) = (&world.world.app, &world.world.engine);
        let passed = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let reading = Arc::clone(&passed);
        app.clock()
            .set(move || Instant::now() + Duration::from_secs(reading.load(Ordering::Relaxed)));
        engine.reopen_without_extensions(id);
        if hangs {
            engine.defer_component_loads(true);
        } else {
            engine.fail_component_loads(usize::MAX);
        }
        world.adopt_and_load(id);
        if hangs {
            assert_eq!(world.request(AFTER), Some(true), "nothing waited");
            passed.store(NAVIGATION_HOLD_FOR.as_secs(), Ordering::Relaxed);
            app.clock().moved();
        }
        world.wait_until_let_go(id);
        assert_eq!(world.times_opened(AFTER), 1);
    }
}

#[test]
fn a_private_page_the_engine_opened_brings_back_the_blocker_of_its_profile() {
    let (world, id) = BlockerWorld::left_without_pages(EngineBackend::Linux);
    let (app, engine) = (&world.world.app, &world.world.engine);
    let window = world.open_window(WindowKind::Incognito, "https://private.example/");
    let state = app.store().snapshot();
    let private = &state.window(window.as_str()).unwrap().profile_id;
    let private = app.engine_profile(private).unwrap();
    assert_ne!(private, id);
    world.wait_until_idle(id);
    app.bridge.lock().blocker.maybe_lost.insert(id);
    engine.reopen_without_extensions(id);
    world.adopt(private, "about:blank");
    world.wait("the blocker never came back", || world.has_blocker(id));
}

#[test]
fn a_page_the_engine_opened_is_let_go_early_while_blocking_is_off() {
    let (world, id) = BlockerWorld::left_without_pages(EngineBackend::Linux);
    let engine = &world.world.engine;
    engine.set_service_handler("ac_component_extension_storage_read", |_, _| {
        Ok(json!({"value": [scripts::OFF_DIRECTIVE]}))
    });
    engine.reopen_without_extensions(id);
    let since = engine.calls().len();
    world.adopt_and_load(id);
    world.wait("the blocker never came back", || world.has_blocker(id));
    world.wait_until_let_go(id);
    let early = |call: &engine::mock::MockCall| {
        matches!(call, engine::mock::MockCall::Profile(
            _, ProfileCommand::ReleaseNavigationHold { reason },
        ) if reason == "blocking is switched off")
    };
    assert!(engine.calls()[since..].iter().any(early));
}

#[test]
fn a_call_on_a_released_profile_ends_at_once_and_the_profile_loads_again() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let world = BlockerWorld::new();
    let app = &world.world.app;
    let profile = world.load();
    world.wait("the blocker's page never closed for being idle", || {
        let bridge = app.bridge.lock();
        bridge.blocker.loaded.contains_key(&profile)
            && bridge.blocker.inheriting.is_empty()
            && !bridge.blocker.is_busy(profile)
            && (bridge.blocker.pages.get(&profile)).is_some_and(|(_, tab)| {
                (world.world.engine.tab_info(*tab)).map_or(true, |info| info.closed)
            })
    });
    let hidden_windows = || {
        (world.world.engine.calls().iter())
            .filter(|call| {
                matches!(
                    call,
                    engine::mock::MockCall::Window(
                        _,
                        engine::WindowCommand::SetInternal { on: true }
                    )
                )
            })
            .count()
    };
    world.world.engine.close_profile(profile);
    let before = hidden_windows();
    let mut call = std::pin::pin!(app.blocker_call(profile, "null".into(), false));
    let at_once = call.as_mut().now_or_never();
    let answer = (at_once.clone()).unwrap_or_else(|| futures::executor::block_on(call));
    let opened = hidden_windows() - before;
    assert!(
        opened <= 1,
        "a released profile cost {opened} hidden windows and ended with {answer:?}"
    );
    assert_eq!(
        at_once,
        Some(Err("profile gone".to_owned())),
        "the call did not end at once: {answer:?}"
    );
    assert!(!app.bridge.lock().blocker.loaded.contains_key(&profile));

    world.show(&world.work);
    world.wait("the profile never came back with its blocker", || {
        app.engine_profile(&world.work).is_some_and(|fresh| {
            fresh != profile && app.bridge.lock().blocker.loaded.contains_key(&fresh)
        })
    });
}
