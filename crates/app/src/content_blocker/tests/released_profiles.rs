use super::*;
use crate::reconcile::ProfileStatus;
use engine::{BrowserEngine as _, WindowCommand, mock::MockCall};
use futures::{FutureExt as _, executor::block_on};

impl BlockerWorld {
    fn with_blocker_page() -> (Self, EngineProfileId) {
        let world = Self::new();
        let app = &world.world.app;
        app.set_content_blocker_idle(Duration::from_secs(60));
        let profile = world.load();
        world.wait("the blocker never settled", || {
            let bridge = app.bridge.lock();
            bridge.blocker.loaded.contains_key(&profile)
                && bridge.blocker.inheriting.is_empty()
                && !bridge.blocker.holds.is_held(profile)
                && !bridge.blocker.is_busy(profile)
        });
        block_on(app.blocker_call(profile, "null".into(), false)).unwrap();
        (world, profile)
    }

    fn hidden_windows_opened(&self) -> usize {
        self.world
            .engine
            .calls()
            .iter()
            .filter(|call| {
                matches!(
                    call,
                    MockCall::Window(_, WindowCommand::SetInternal { on: true })
                )
            })
            .count()
    }

    fn expect_blocker_reloaded(&self, profile: EngineProfileId) {
        self.show(&self.work);
        let app = &self.world.app;
        self.wait("the profile never came back with its blocker", || {
            app.engine_profile(&self.work).is_some_and(|fresh| {
                fresh != profile && app.bridge.lock().blocker.loaded.contains_key(&fresh)
            })
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wait {
    NotStarted,
    ForItsTurn,
    ForTheExtension,
    ForAHiddenWindow,
    ForThePage,
    ForTheAnswer,
    ToRetryARefusedPage,
    ToRetryAFailedAnswer,
}

const WAITS: [Wait; 8] = [
    Wait::NotStarted,
    Wait::ForItsTurn,
    Wait::ForTheExtension,
    Wait::ForAHiddenWindow,
    Wait::ForThePage,
    Wait::ForTheAnswer,
    Wait::ToRetryARefusedPage,
    Wait::ToRetryAFailedAnswer,
];

fn drop_the_profile_during(wait: Wait, takes_its_pages: bool, loads_profile: bool) {
    let at = format!("{wait:?}, pages taken {takes_its_pages}, loads {loads_profile}");
    let (world, profile) = BlockerWorld::with_blocker_page();
    let app = &world.world.app;
    let engine = &world.world.engine;
    let ask = |loads| Box::pin(app.blocker_call(profile, "null".into(), loads));
    let page = || app.bridge.lock().blocker.pages.get(&profile).copied();
    let (window, tab) = page().expect("the call left its page open");
    let hold_answers = || {
        engine
            .gate()
            .hold(|kind| matches!(kind, engine::mock_gate::HeldKind::Evaluate { .. }))
    };
    let mut ahead = None;
    match wait {
        Wait::NotStarted => {}
        Wait::ForItsTurn => {
            hold_answers();
            let mut first = ask(false);
            assert!((&mut first).now_or_never().is_none(), "{at}");
            ahead = Some(first);
        }
        Wait::ForTheExtension => {
            app.bridge.lock().blocker.loaded.remove(&profile);
            engine.defer_component_loads(true);
        }
        Wait::ForAHiddenWindow => {
            app.close_blocker_page(profile);
            app.close_blocker_window(profile);
            world.world.pump();
            let start = Instant::now();
            app.set_clock(move || start);
            ui::sidebar::pager::with_pager(world.window.as_str(), |pager| {
                pager.sync(&world.personal, Some(0), start);
                pager.page_to(&world.work, 1, start, true);
            });
        }
        Wait::ForThePage => {
            let url = engine.tab_info(tab).unwrap().url;
            engine.set_page(tab, &url, true).unwrap();
        }
        Wait::ForTheAnswer => hold_answers(),
        Wait::ToRetryARefusedPage => engine.fail_tab_listing(window, true),
        Wait::ToRetryAFailedAnswer => {
            let failed = std::sync::atomic::AtomicBool::new(false);
            engine.set_evaluator(move |_, _| {
                Ok(Some(if failed.swap(true, Ordering::SeqCst) {
                    json!({"value": null})
                } else {
                    json!({"error": "no answer"})
                }))
            });
        }
    }
    let mut call = ask(loads_profile);
    if wait != Wait::NotStarted {
        assert!((&mut call).now_or_never().is_none(), "{at}: never waited");
    }

    app.hold_blocker_navigations(profile);
    let before = world.hidden_windows_opened();
    let left_open = page().map(|(_, tab)| tab);
    engine.close_profile(profile);
    if let Some(tab) = left_open.filter(|_| takes_its_pages) {
        let _ = engine.tab_command(tab, TabCommand::CloseNow);
    }
    engine.gate().stop_holding();
    engine.gate().release_all();
    engine.defer_component_loads(false);
    engine.finish_component_loads();
    if wait == Wait::ForAHiddenWindow {
        app.set_clock(move || Instant::now() + Duration::from_secs(1));
    }
    if wait == Wait::ForThePage {
        let url = engine.tab_info(tab).map(|info| info.url);
        let _ = url.and_then(|url| engine.set_page(tab, &url, false));
    }
    let ahead = ahead.map(block_on);
    let answers = [
        ahead.unwrap_or(Ok(Value::Null)),
        block_on(call),
        block_on(ask(loads_profile)),
    ];

    let windows_opened = world.hidden_windows_opened() - before;
    assert!(
        windows_opened <= 1,
        "{at}: {windows_opened} hidden windows, {answers:?}"
    );
    if app.engine_profile(&world.work) == Some(profile) {
        assert!(
            !takes_its_pages && answers.iter().all(Result::is_ok),
            "{at}: the dropped profile is still in use, {answers:?}"
        );
        return;
    }
    {
        let bridge = app.bridge.lock();
        assert!(!bridge.blocker.loaded.contains_key(&profile), "{at}");
        assert!(!bridge.blocker.pages.contains_key(&profile), "{at}");
        assert!(!bridge.blocker.holds.is_held(profile), "{at}");
    }
    world.wait("a hidden window stayed with the dropped profile", || {
        app.hidden_wake();
        app.hidden(|book| {
            book.windows_of(Some(profile), Some(crate::hidden_windows::Purpose::Blocker))
        })
        .is_empty()
    });
    world.expect_blocker_reloaded(profile);
}

#[test]
fn every_wait_of_a_blocker_call_survives_the_engine_dropping_its_profile() {
    let _scope = crate::control_scope::ControlScope::isolated();
    for wait in WAITS {
        for takes_its_pages in [false, true] {
            for loads_profile in [false, true] {
                if loads_profile || wait != Wait::ForTheExtension {
                    drop_the_profile_during(wait, takes_its_pages, loads_profile);
                }
            }
        }
    }
}

#[test]
fn a_call_on_a_released_profile_ends_at_once_and_the_profile_loads_again() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (world, profile) = BlockerWorld::with_blocker_page();
    let app = &world.world.app;
    app.close_blocker_page(profile);
    app.close_blocker_window(profile);
    world.world.pump();
    world.world.engine.close_profile(profile);
    let before = world.hidden_windows_opened();
    app.take_dirty();
    let mut call = std::pin::pin!(app.blocker_call(profile, "null".into(), false));
    let at_once = call.as_mut().now_or_never();
    let answer = at_once.clone().unwrap_or_else(|| block_on(call));
    let opened = world.hidden_windows_opened() - before;
    assert!(
        opened <= 1,
        "a released profile cost {opened} hidden windows and ended with {answer:?}"
    );
    assert_eq!(
        at_once,
        Some(Err("profile gone".to_owned())),
        "the call did not end at once: {answer:?}"
    );
    assert!(app.take_dirty());
    {
        let bridge = app.bridge.lock();
        assert!(!bridge.blocker.loaded.contains_key(&profile));
        assert!(!bridge.blocker.idle_watching.contains(&profile));
        assert!(!bridge.blocker.idle_deadlines.contains_key(&profile));
    }
    world.expect_blocker_reloaded(profile);
}

#[test]
fn a_refused_page_only_ends_queued_work_and_holds_for_a_confirmed_drop() {
    for status in [
        ProfileStatus::Live,
        ProfileStatus::Gone,
        ProfileStatus::Indeterminate,
    ] {
        for loads in [false, true] {
            for held in [false, true] {
                let _scope = crate::control_scope::ControlScope::isolated();
                let (world, profile) = BlockerWorld::with_blocker_page();
                let app = &world.world.app;
                let engine = &world.world.engine;
                if held {
                    app.hold_blocker_navigations(profile);
                }
                let generation = app.bridge.lock().blocker.holds.generation(profile);
                assert_eq!(generation.is_some(), held);
                let window = app.bridge.lock().blocker.pages[&profile].0;
                engine.fail_tab_listing(window, true);
                let lock = app.bridge.lock().blocker.lock_for(profile);
                let turn = lock.try_lock().unwrap();
                let mut call = std::pin::pin!(app.blocker_call(profile, "null".into(), loads));
                assert!(call.as_mut().now_or_never().is_none());
                match status {
                    ProfileStatus::Live => {}
                    ProfileStatus::Gone => engine.close_profile(profile),
                    ProfileStatus::Indeterminate => {
                        engine.fail_profile_info(profile, Some(EngineError::NotStarted))
                    }
                }
                drop(turn);
                let answer = call.as_mut().now_or_never();
                if status == ProfileStatus::Gone {
                    assert_eq!(answer, Some(Err("profile gone".into())));
                    assert_eq!(app.engine_profile(&world.work), None);
                    let bridge = app.bridge.lock();
                    assert!(!bridge.blocker.holds.is_held(profile));
                    assert!(!bridge.blocker.locks.contains_key(&profile));
                    assert!(!bridge.blocker.loaded.contains_key(&profile));
                } else {
                    assert_eq!(answer, None);
                    assert_eq!(app.engine_profile(&world.work), Some(profile));
                    assert_eq!(
                        app.bridge.lock().blocker.holds.generation(profile),
                        generation
                    );
                    assert!(app.bridge.lock().blocker.loaded.contains_key(&profile));
                    engine.fail_profile_info(profile, None);
                    engine.fail_tab_listing(window, false);
                    block_on(call).unwrap();
                }
            }
        }
    }
}

#[test]
fn copying_settings_to_a_dropped_profile_finishes_the_write_without_retrying() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (world, profile) = BlockerWorld::with_blocker_page();
    let app = &world.world.app;
    let copied = || app.bridge.lock().blocker.writes[&profile].settled();
    let before = copied().unwrap();
    app.close_blocker_page(profile);
    world.world.engine.close_profile(profile);
    app.inherit_default(profile);
    world.wait("the copy kept retrying", || {
        !app.bridge.lock().blocker.inheriting.contains_key(&profile)
    });
    assert_eq!(copied(), Some(before + 1));
    assert_ne!(app.engine_profile(&world.work), Some(profile));
}
