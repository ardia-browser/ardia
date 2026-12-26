use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_engine::{BrowserEngine, EngineTabId};
use ardia_state::{TabId, WindowId};

use crate::coordinator::AppCoordinator;

pub(crate) const LEAVING_GIVE_UP: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeavingPage {
    Chromium { page: EngineTabId, confirmed: bool },
    Webkit(u64),
}

struct Leaving {
    id: u64,
    tab: TabId,
    page: LeavingPage,
    until: Instant,
}

#[derive(Default)]
pub(crate) struct LeavingPages {
    on_screen: HashMap<WindowId, Vec<TabId>>,
    leaving: Vec<Leaving>,
    last: u64,
}

impl LeavingPages {
    fn on_screen(&self, tab: &TabId) -> bool {
        self.on_screen.values().any(|shown| shown.contains(tab))
    }

    fn keep(&mut self, tab: &TabId, page: LeavingPage, until: Instant) -> u64 {
        self.last += 1;
        self.leaving.push(Leaving {
            id: self.last,
            tab: tab.clone(),
            page,
            until,
        });
        self.last
    }

    fn show(&mut self, window: &WindowId, shown: Vec<TabId>) -> Vec<Leaving> {
        if shown.is_empty() {
            self.on_screen.remove(window);
        } else {
            self.on_screen.insert(window.clone(), shown);
        }
        let on_screen = &self.on_screen;
        self.leaving
            .extract_if(.., |left| {
                !on_screen.values().any(|shown| shown.contains(&left.tab))
            })
            .collect()
    }

    fn give_up(&mut self, id: u64, now: Instant) -> Option<Result<Leaving, Duration>> {
        let at = self.leaving.iter().position(|left| left.id == id)?;
        let early = self.leaving[at].until.saturating_duration_since(now);
        Some(if early.is_zero() {
            Ok(self.leaving.remove(at))
        } else {
            Err(early)
        })
    }
}

impl AppCoordinator {
    fn waits_to_leave(&self, tab: &TabId) -> bool {
        if self.is_shutting_down() {
            return false;
        }
        let listed = self.store().snapshot().tab(tab.as_str()).is_some();
        let bridge = self.bridge.lock();
        let closing = bridge.tab_runtime.get(tab).is_some_and(|r| r.closing);
        (!listed || closing) && bridge.leaving_pages.on_screen(tab)
    }

    fn keep_until_off_screen(&self, tab: &TabId, page: LeavingPage) {
        let until = self.clock_now() + LEAVING_GIVE_UP;
        let id = self.bridge.lock().leaving_pages.keep(tab, page, until);
        ardia_telemetry::counts::count("closed_pages_kept_until_off_screen");
        self.give_up_in(id, LEAVING_GIVE_UP);
    }

    pub(crate) fn leave_chromium_page(
        &self,
        tab: &TabId,
        page: EngineTabId,
        confirmed: bool,
        engine: &Arc<dyn BrowserEngine>,
    ) {
        if self.waits_to_leave(tab) {
            self.keep_until_off_screen(tab, LeavingPage::Chromium { page, confirmed });
        } else {
            self.close_left_page(tab, page, confirmed, engine);
        }
    }

    pub(crate) fn leave_webkit_page(&self, tab: &TabId) {
        if self.waits_to_leave(tab)
            && let Some(left) = crate::webkit::page::leave(tab)
        {
            self.keep_until_off_screen(tab, LeavingPage::Webkit(left));
        } else {
            crate::webkit::page::close(tab);
        }
    }

    fn give_up_in(&self, id: u64, delay: Duration) {
        let timed = self.later_under(
            "ardia-leaving-page",
            crate::counted::token(),
            delay,
            move |me| me.give_up_waiting(id),
        );
        if !timed {
            let far = self.clock_now() + LEAVING_GIVE_UP;
            let gone = self.bridge.lock().leaving_pages.give_up(id, far);
            if let Some(Ok(left)) = gone {
                self.close_leaving_page(left);
            }
        }
    }

    fn give_up_waiting(&self, id: u64) {
        let now = self.clock_now();
        let gone = self.bridge.lock().leaving_pages.give_up(id, now);
        match gone {
            Some(Ok(left)) => self.close_leaving_page(left),
            Some(Err(early)) => self.give_up_in(id, early),
            None => {}
        }
    }

    pub(crate) fn note_pages_on_screen(&self, window: &WindowId, shown: Vec<TabId>) {
        let gone = self.bridge.lock().leaving_pages.show(window, shown);
        for left in gone {
            self.close_leaving_page(left);
        }
    }

    fn close_leaving_page(&self, left: Leaving) {
        match left.page {
            LeavingPage::Webkit(page) => crate::webkit::page::close_left(page),
            LeavingPage::Chromium { page, confirmed } => {
                if let Some(engine) = self.engine() {
                    self.close_left_page(&left.tab, page, confirmed, &engine);
                }
            }
        }
    }

    pub(crate) fn close_left_page(
        &self,
        tab: &TabId,
        page: EngineTabId,
        confirmed: bool,
        engine: &Arc<dyn BrowserEngine>,
    ) {
        let closed = if confirmed {
            engine.close_now(page)
        } else {
            engine.close(page)
        };
        if let Err(problem) = closed
            && !problem.is_gone()
        {
            log::warn!("{tab}'s old page didn't close: {problem}");
        }
        self.schedule_memory_trim();
    }
}

#[cfg(test)]
mod tests {
    use ardia_state::actions::Action;
    use ardia_ui::UiHost;

    use super::*;
    use crate::tab_lifecycle::tests::World;

    struct Closing {
        world: World,
        window: WindowId,
        page: EngineTabId,
        start: Instant,
    }

    impl Closing {
        fn new() -> Closing {
            let world = World::new(1);
            let start = Instant::now();
            world.app.set_clock(move || start);
            let window = world.app.store().snapshot().window_order[0].clone();
            let page = world.engine_tab(&world.front);
            world
                .app
                .pages_on_screen(&window, vec![world.front.clone()]);
            world.pump();
            Closing {
                world,
                window,
                page,
                start,
            }
        }

        fn close(&self, tab: &TabId) {
            let _ = self.world.app.dispatch_action(Action::CloseTabs {
                tabs: vec![tab.clone()],
                last_closes_window: false,
            });
            self.world.pump();
            assert!(self.world.app.engine_tab(tab).is_none());
            assert!(
                self.world
                    .app
                    .store()
                    .snapshot()
                    .tab(tab.as_str())
                    .is_none()
            );
        }

        fn lives(&self) -> bool {
            self.world
                .engine
                .tab_info(self.page)
                .is_ok_and(|info| !info.closed)
        }
    }

    #[test]
    fn a_closed_page_lives_until_its_window_shows_a_frame_without_it() {
        let closing = Closing::new();
        closing.close(&closing.world.front);
        assert!(closing.lives(), "the window still shows the closed page");
        let next = closing.world.hidden[0].clone();
        closing
            .world
            .app
            .pages_on_screen(&closing.window, vec![next]);
        closing.world.pump();
        assert!(!closing.lives());
        assert!(
            closing
                .world
                .app
                .bridge
                .lock()
                .leaving_pages
                .leaving
                .is_empty()
        );
    }

    #[test]
    fn a_page_that_asked_before_it_closed_also_waits_for_its_window() {
        let closing = Closing::new();
        {
            let mut bridge = closing.world.app.bridge.lock();
            bridge
                .leave_states
                .insert(closing.page, crate::coordinator::LeaveState::Confirmed);
            bridge.runtime_mut(&closing.world.front).closing = true;
        }
        let engine = closing.world.app.engine().expect("an engine");
        closing
            .world
            .app
            .retire_engine_tab(&closing.world.front, closing.page, &engine);
        assert!(closing.lives(), "its tab is still in the window");
        closing
            .world
            .app
            .pages_on_screen(&closing.window, Vec::new());
        closing.world.pump();
        assert!(!closing.lives());
    }

    #[test]
    fn a_page_replaced_in_a_tab_that_stays_open_closes_at_once() {
        let closing = Closing::new();
        let engine = closing.world.app.engine().expect("an engine");
        closing
            .world
            .app
            .retire_engine_tab(&closing.world.front, closing.page, &engine);
        assert!(!closing.lives());
    }

    #[test]
    fn a_page_using_the_camera_microphone_or_screen_closes_at_once() {
        for access in [
            [true, false, false],
            [false, true, false],
            [false, false, true],
        ] {
            let closing = Closing::new();
            let [camera, microphone, screen] = access;
            let mut bridge = closing.world.app.bridge.lock();
            bridge.runtime_mut(&closing.world.front).media_access =
                Some(ardia_engine::MediaAccess {
                    camera,
                    microphone,
                    screen,
                });
            drop(bridge);
            closing.close(&closing.world.front);
            assert!(!closing.lives(), "{access:?}");
        }
    }

    #[test]
    fn a_page_out_of_sight_closes_at_once() {
        let mut closing = Closing::new();
        let hidden = closing.world.hidden[0].clone();
        closing.page = closing.world.engine_tab(&hidden);
        closing.close(&hidden);
        assert!(!closing.lives());
    }

    #[test]
    fn a_closed_page_goes_even_when_its_window_never_draws_again() {
        let closing = Closing::new();
        closing.close(&closing.world.front);
        let app = &closing.world.app;
        let id = app.bridge.lock().leaving_pages.last;
        let start = closing.start;
        app.set_clock(move || start + LEAVING_GIVE_UP / 2);
        app.give_up_waiting(id);
        assert!(closing.lives(), "half the time is left");
        app.set_clock(move || start + LEAVING_GIVE_UP);
        app.give_up_waiting(id);
        assert!(!closing.lives());
    }

    #[test]
    fn a_window_that_goes_away_takes_its_closed_pages_along() {
        let closing = Closing::new();
        closing.close(&closing.world.front);
        closing
            .world
            .app
            .unregister_gpui_window(closing.window.clone());
        closing.world.pump();
        assert!(!closing.lives());
    }

    #[derive(Clone, Copy, Debug)]
    enum Step {
        Show(usize, Option<usize>),
        Close(usize),
        Wait,
        GiveUp(u64),
    }

    #[test]
    fn no_order_of_events_closes_a_page_a_window_shows_or_keeps_one_nobody_shows() {
        const LENGTH: u32 = 5;
        let steps: Vec<Step> = (0..2)
            .flat_map(|window| [None, Some(0), Some(1)].map(|tab| Step::Show(window, tab)))
            .chain([0, 1].map(Step::Close))
            .chain([Step::Wait])
            .chain([1, 2].map(Step::GiveUp))
            .collect();
        let tab = |index: usize| TabId::new(format!("t{index}"));
        let window = |index: usize| WindowId::new(format!("w{index}"));
        let start = Instant::now();
        for number in 0..steps.len().pow(LENGTH) {
            let mut book = LeavingPages::default();
            let mut screens = [None, None];
            let mut now = start;
            let mut rest = number;
            let mut path = Vec::new();
            for _ in 0..LENGTH {
                let step = steps[rest % steps.len()];
                rest /= steps.len();
                path.push(step);
                match step {
                    Step::Show(at, shown) => {
                        screens[at] = shown;
                        for left in book.show(&window(at), shown.map(tab).into_iter().collect()) {
                            let shown = screens.iter().flatten().any(|on| tab(*on) == left.tab);
                            assert!(!shown, "{path:?}");
                        }
                    }
                    Step::Close(index) => {
                        let shown = screens.contains(&Some(index));
                        assert_eq!(book.on_screen(&tab(index)), shown, "{path:?}");
                        if shown {
                            let until = now + LEAVING_GIVE_UP;
                            book.keep(&tab(index), LeavingPage::Webkit(0), until);
                        }
                    }
                    Step::Wait => now += LEAVING_GIVE_UP,
                    Step::GiveUp(id) => {
                        let until = book.leaving.iter().find(|left| left.id == id);
                        let until = until.map(|left| left.until);
                        let gone = matches!(book.give_up(id, now), Some(Ok(_)));
                        assert_eq!(gone, until.is_some_and(|until| until <= now), "{path:?}");
                    }
                }
                for left in &book.leaving {
                    let shown = screens.iter().flatten().any(|on| tab(*on) == left.tab);
                    assert!(shown, "{path:?}");
                }
            }
            now += LEAVING_GIVE_UP;
            for id in 1..=book.last {
                book.give_up(id, now);
            }
            assert!(book.leaving.is_empty(), "{path:?}");
        }
    }
}
