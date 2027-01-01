use super::{AppCoordinator, Applied, BrowserEngine, Duration, EngineTabId, TabId};

const IMMEDIATE_ATTEMPTS: u8 = 2;
const RETRY_DELAY: Duration = Duration::from_millis(250);

impl AppCoordinator {
    pub(super) fn discard_frozen(
        &self,
        tab: &TabId,
        page: EngineTabId,
        engine: &dyn BrowserEngine,
        next: &mut Applied,
    ) {
        if next.frozen_refusals >= IMMEDIATE_ATTEMPTS && self.defer_frozen_retry() {
            return;
        }
        next.asleep = match engine.discard(page) {
            Ok(true) => true,
            Ok(false) => engine
                .tab_info(page)
                .is_ok_and(|info| !info.closed && info.discarded),
            Err(_) => false,
        };
        if next.asleep {
            next.frozen_refusals = 0;
            self.suspend_media_for_discard(tab);
        } else {
            next.frozen_refusals = next.frozen_refusals.saturating_add(1);
        }
    }

    fn defer_frozen_retry(&self) -> bool {
        if self.bridge.lock().frozen_retry_pending {
            return true;
        }
        let started = self.later_under(
            "ardia-frozen-discard",
            crate::counted::token(),
            RETRY_DELAY,
            |app| {
                let mut bridge = app.bridge.lock();
                bridge.frozen_retry_pending = false;
                for runtime in bridge.tab_runtime.values_mut() {
                    if let Some(applied) = &mut runtime.engine.applied {
                        applied.frozen_refusals = 0;
                    }
                }
            },
        );
        self.bridge.lock().frozen_retry_pending = started;
        started
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::held_clock_tests::HeldClock;
    use crate::tab_lifecycle::tests::World;
    use engine::TabAction;
    use engine::mock::MockCall;
    use state::model::PageKind;
    use std::sync::Arc;

    fn capturing_frozen_pages(world: &World) -> Arc<state::BrowserState> {
        let mut state = (*world.app.store().snapshot()).clone();
        let tabs = Arc::make_mut(&mut state.tabs);
        for tab in &world.hidden {
            Arc::make_mut(tabs.get_mut(tab).unwrap()).page.kind = PageKind::Frozen {
                holder: world.front.clone(),
            };
            world
                .engine
                .simulate_capture(world.engine_tab(tab), true)
                .unwrap();
        }
        state.refresh_frozen_count();
        world.app.store().replace(state);
        world.app.store().snapshot()
    }

    #[test]
    fn frozen_discard_refusals_share_one_retry_across_a_reconcile_burst() {
        let world = World::new(2);
        let clock = HeldClock::for_posts();
        let engine = world.app.engine().unwrap();
        let state = capturing_frozen_pages(&world);
        world.engine.take_calls();
        for _ in 0..64 {
            world.app.apply_tab_settings(&state, &engine, false);
        }
        world.pump();
        let attempts = |tab: &TabId| {
            let call = MockCall::TabAction(world.engine_tab(tab), TabAction::Discard);
            world.engine.calls().iter().filter(|c| **c == call).count()
        };
        for tab in &world.hidden {
            assert_eq!(attempts(tab), 2);
            let bridge = world.app.bridge.lock();
            assert!(!bridge.runtime(tab).asleep());
            assert!(!bridge.media.waiting_for_wake.contains(tab));
        }
        assert_eq!(clock.waiting(), 1);
        let released = &world.hidden[0];
        world
            .engine
            .simulate_capture(world.engine_tab(released), false)
            .unwrap();
        world.app.feed.take();
        let runs = world.app.reconcile_runs();
        clock.advance(RETRY_DELAY - Duration::from_millis(1));
        assert_eq!(clock.waiting(), 1);
        assert!(!world.app.has_pending_work());
        clock.advance(Duration::from_millis(1));
        assert_eq!(world.app.queued_jobs(), 1);
        world.pump();
        assert!(world.app.reconcile_runs() > runs);
        assert!(!world.app.bridge.lock().frozen_retry_pending);
        assert_eq!(attempts(released), 3);
        assert!(
            engine
                .tab_info(world.engine_tab(released))
                .unwrap()
                .discarded
        );
        let bridge = world.app.bridge.lock();
        assert!(bridge.runtime(released).asleep());
        assert!(bridge.media.waiting_for_wake.contains(released));
        assert!(!bridge.runtime(&world.hidden[1]).asleep());
    }

    #[test]
    fn frozen_retries_recheck_visibility_and_fall_back_if_scheduling_fails() {
        for refusals in 0..=3 {
            for show in [false, true] {
                for timer_available in [false, true] {
                    let world = World::new(1);
                    let clock = HeldClock::for_posts();
                    let tab = &world.hidden[0];
                    let page = world.engine_tab(tab);
                    let engine = world.app.engine().unwrap();
                    let state = capturing_frozen_pages(&world);
                    let window = &state.tabs[tab].window_id;
                    let reconcile = || world.app.apply_tab_settings(&state, &engine, false);
                    for _ in 0..refusals {
                        reconcile();
                    }
                    if show {
                        world
                            .app
                            .bridge
                            .lock()
                            .shown
                            .get_mut(window)
                            .unwrap()
                            .push(tab.clone());
                        reconcile();
                    }
                    world.engine.simulate_capture(page, false).unwrap();
                    world.app.feed.take();
                    world.engine.take_calls();
                    if !timer_available {
                        clock.refuse_next();
                    }
                    reconcile();
                    let deferred = refusals == 3 || (refusals == 2 && timer_available);
                    let called = || {
                        world
                            .engine
                            .calls()
                            .contains(&MockCall::TabAction(page, TabAction::Discard))
                    };
                    assert_eq!(called(), !show && !deferred);
                    if show {
                        world
                            .app
                            .bridge
                            .lock()
                            .shown
                            .get_mut(window)
                            .unwrap()
                            .retain(|id| id != tab);
                        reconcile();
                        assert!(called());
                    }
                    assert_eq!(
                        world.app.bridge.lock().runtime(tab).asleep(),
                        show || !deferred
                    );
                }
            }
        }
    }
}
