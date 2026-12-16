use std::sync::Weak;
use std::time::Duration;

use crate::coordinator::AppCoordinator;

const POLL: Duration = Duration::from_millis(32);
const LONGEST: Duration = Duration::from_secs(1);

pub(super) async fn wait(me: &Weak<AppCoordinator>) {
    let Some(clock) = me.upgrade().map(|me| me.clock()) else {
        return;
    };
    let give_up = clock.now() + LONGEST;
    while ardia_ui::sidebar::pager::any_paging() && clock.now() < give_up {
        if clock.sleep("ardia-blocker-pager-rest", POLL).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use ardia_engine::mock::MockCall;
    use ardia_engine::{
        BrowserEngine, EngineProfileId, MockBrowserEngine, ProfileCommand, WindowCommand,
    };
    use ardia_state::{BrowserState, BrowserStore, ProfileId, ids::IdGen};
    use ardia_ui::sidebar::motion_clock;
    use ardia_ui::sidebar::pager::with_pager;
    use serde_json::{Value, json};

    use crate::coordinator::AppCoordinator;

    const WINDOW: &str = "w1";

    struct Slide;

    impl Slide {
        fn begin() -> Slide {
            motion_clock::step_by_hand();
            let now = motion_clock::now();
            with_pager(WINDOW, |pager| {
                pager.sync(&ProfileId::new("a"), Some(0), now);
                pager.follow(&ProfileId::new("b"), 1, now, true);
            });
            Slide
        }

        fn end(&self) {
            motion_clock::advance(Duration::from_secs(2));
            with_pager(WINDOW, |pager| pager.position(motion_clock::now()));
        }

        fn runs_out_in_a_window_that_draws_no_frame(&self) {
            motion_clock::advance(Duration::from_secs(2));
        }
    }

    impl Drop for Slide {
        fn drop(&mut self) {
            motion_clock::run_freely();
        }
    }

    struct ColdProfile {
        app: Arc<AppCoordinator>,
        engine: Arc<MockBrowserEngine>,
        profile: EngineProfileId,
        now: Arc<parking_lot::Mutex<Instant>>,
        reads: Arc<AtomicUsize>,
        follows: Arc<AtomicUsize>,
    }

    impl ColdProfile {
        fn new() -> ColdProfile {
            let engine = Arc::new(MockBrowserEngine::started());
            let reads = Arc::new(AtomicUsize::new(0));
            let follows = Arc::new(AtomicUsize::new(0));
            engine.set_evaluator({
                let (reads, follows) = (Arc::clone(&reads), Arc::clone(&follows));
                move |_, code| {
                    if code.contains("whitelist: [...t.whitelist].sort()") {
                        reads.fetch_add(1, Ordering::SeqCst);
                        return Ok(Some(
                            json!({"value": {"lists": ["easylist"], "whitelist": []}}),
                        ));
                    }
                    if code.contains("const want = ") {
                        follows.fetch_add(1, Ordering::SeqCst);
                    }
                    Ok(Some(json!({"value": Value::Null})))
                }
            });
            let store = Arc::new(BrowserStore::in_memory(
                BrowserState::default(),
                IdGen::new(1),
            ));
            let app =
                AppCoordinator::new(store, engine.clone(), crate::CoordinatorConfig::default());
            let now = Arc::new(parking_lot::Mutex::new(Instant::now()));
            let reading = Arc::clone(&now);
            app.set_clock(move || *reading.lock());
            app.set_content_blocker_extension(Some("blocker-fixture".into()));
            app.start();
            app.pump();
            let default = futures::executor::block_on(engine.load_profile("Profile 1")).unwrap();
            let profile = futures::executor::block_on(engine.load_profile("Profile 2")).unwrap();
            {
                let mut bridge = app.bridge.lock();
                bridge.blocker.default_profile = Some(default);
                bridge.blocker.loaded.insert(default, "blocker-id".into());
                bridge.blocker.default_settled = true;
            }
            ColdProfile {
                app,
                engine,
                profile,
                now,
                reads,
                follows,
            }
        }

        fn finishes_loading(&self) {
            self.app
                .content_blocker_profile_loaded(&ProfileId::from("work"), self.profile);
        }

        fn run_for(&self, real: Duration) {
            let end = Instant::now() + real;
            while Instant::now() < end {
                self.app.pump();
                self.app.poll_parked();
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn until(&self, what: &str, done: impl Fn(&ColdProfile) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !done(self) {
                assert!(Instant::now() < deadline, "{what}");
                self.run_for(Duration::from_millis(10));
            }
        }

        fn pass(&self, by: Duration) {
            *self.now.lock() += by;
            self.app.clock().moved();
        }

        fn hidden_windows(&self) -> usize {
            self.engine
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

        fn held(&self) -> bool {
            self.engine.calls().iter().any(|call| {
                matches!(
                    call,
                    MockCall::Profile(id, ProfileCommand::HoldNavigationsUntilRulesetsOf { .. })
                        if *id == self.profile
                )
            })
        }

        fn released(&self) -> bool {
            self.engine.calls().iter().any(|call| {
                matches!(
                    call,
                    MockCall::Profile(id, ProfileCommand::ReleaseNavigationHoldReady)
                        if *id == self.profile
                )
            })
        }

        fn inherited(&self) -> bool {
            self.follows.load(Ordering::SeqCst) == 1 && self.released()
        }
    }

    #[test]
    fn a_profile_that_loads_during_a_slide_starts_no_blocker_window_until_the_slide_rests() {
        let cold = ColdProfile::new();
        let slide = Slide::begin();
        cold.finishes_loading();
        cold.run_for(Duration::from_millis(150));
        assert_eq!(
            cold.hidden_windows(),
            0,
            "a hidden blocker window was made on the main thread inside the slide"
        );
        assert_eq!(
            cold.reads.load(Ordering::SeqCst),
            0,
            "the default profile's settings were read inside the slide"
        );
        assert!(cold.held(), "the profile's pages stay held while it waits");
        assert!(!cold.released());

        slide.end();
        cold.pass(Duration::from_millis(40));
        cold.until("the profile never inherited once the slide rested", |c| {
            c.inherited()
        });
        assert!(cold.hidden_windows() > 0);
        assert_eq!(cold.reads.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_slide_that_never_rests_holds_the_blocker_back_only_for_a_moment() {
        let cold = ColdProfile::new();
        let _slide = Slide::begin();
        cold.finishes_loading();
        cold.run_for(Duration::from_millis(100));
        assert_eq!(cold.hidden_windows(), 0, "waiting for the slide to rest");

        cold.pass(Duration::from_secs(2));
        cold.until(
            "a slide stuck mid-motion held the blocker back for good",
            |c| c.inherited(),
        );
    }

    #[test]
    fn a_slide_that_ran_out_in_a_window_that_draws_no_frame_does_not_hold_the_blocker_back() {
        let cold = ColdProfile::new();
        let slide = Slide::begin();
        cold.finishes_loading();
        cold.run_for(Duration::from_millis(100));
        assert_eq!(cold.hidden_windows(), 0, "waiting for the slide to rest");

        slide.runs_out_in_a_window_that_draws_no_frame();
        cold.pass(Duration::from_millis(40));
        cold.until(
            "a window that stopped drawing mid-slide held the blocker back",
            |c| c.inherited(),
        );
    }

    #[test]
    fn a_profile_that_loads_with_no_slide_inherits_at_once() {
        let cold = ColdProfile::new();
        cold.finishes_loading();
        assert!(cold.hidden_windows() > 0, "the blocker started on load");
        cold.until("the profile never inherited", |c| c.inherited());
    }
}
