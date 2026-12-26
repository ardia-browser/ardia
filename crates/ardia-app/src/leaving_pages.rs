use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use ardia_engine::{BrowserEngine, EngineTabId};
use ardia_state::{TabId, WindowId};

use crate::coordinator::AppCoordinator;

pub(crate) const LEAVES_SCREEN_WITHIN: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LeavingPage {
    Chromium { page: EngineTabId, confirmed: bool },
    Webkit,
}

#[derive(Default)]
pub(crate) struct LeavingPages {
    on_screen: HashMap<WindowId, Vec<TabId>>,
    leaving: Vec<(u64, TabId, LeavingPage)>,
    last: u64,
}

impl LeavingPages {
    fn on_screen(&self, tab: &TabId) -> bool {
        self.on_screen.values().any(|shown| shown.contains(tab))
    }

    fn keep(&mut self, tab: &TabId, page: LeavingPage) -> Option<u64> {
        if !self.on_screen(tab) {
            return None;
        }
        self.last += 1;
        self.leaving.push((self.last, tab.clone(), page));
        Some(self.last)
    }

    fn show(&mut self, window: &WindowId, shown: Vec<TabId>) -> Vec<(TabId, LeavingPage)> {
        if shown.is_empty() {
            self.on_screen.remove(window);
        } else {
            self.on_screen.insert(window.clone(), shown);
        }
        let on_screen = &self.on_screen;
        self.leaving
            .extract_if(.., |(_, tab, _)| {
                !on_screen.values().any(|shown| shown.contains(tab))
            })
            .map(|(_, tab, page)| (tab, page))
            .collect()
    }

    fn give_up(&mut self, kept: u64) -> Option<(TabId, LeavingPage)> {
        let at = self.leaving.iter().position(|(id, _, _)| *id == kept)?;
        let (_, tab, page) = self.leaving.remove(at);
        Some((tab, page))
    }

    fn take_webkit(&mut self, tab: &TabId) -> bool {
        let before = self.leaving.len();
        self.leaving
            .retain(|(_, left, page)| left != tab || *page != LeavingPage::Webkit);
        self.leaving.len() != before
    }
}

impl AppCoordinator {
    pub(crate) fn kept_until_off_screen(&self, tab: &TabId, page: LeavingPage) -> bool {
        if self.is_shutting_down() {
            return false;
        }
        let listed = self.store().snapshot().tab(tab.as_str()).is_some();
        let kept = {
            let mut bridge = self.bridge.lock();
            let closing = bridge.tab_runtime.get(tab).is_some_and(|r| r.closing);
            if listed && !closing {
                return false;
            }
            bridge.leaving_pages.keep(tab, page)
        };
        let Some(kept) = kept else {
            return false;
        };
        ardia_telemetry::counts::count("closed_pages_kept_until_off_screen");
        let timed = self.later_under(
            "ardia-leaving-page",
            crate::counted::token(),
            LEAVES_SCREEN_WITHIN,
            move |me| me.give_up_waiting(kept),
        );
        if !timed {
            self.give_up_waiting(kept);
        }
        true
    }

    fn give_up_waiting(&self, kept: u64) {
        let gone = self.bridge.lock().leaving_pages.give_up(kept);
        if let Some((tab, page)) = gone {
            self.close_leaving_page(&tab, page);
        }
    }

    pub(crate) fn note_pages_on_screen(&self, window: &WindowId, shown: Vec<TabId>) {
        let gone = self.bridge.lock().leaving_pages.show(window, shown);
        for (tab, page) in gone {
            self.close_leaving_page(&tab, page);
        }
    }

    pub(crate) fn close_webkit_page_left_in(&self, tab: &TabId) {
        if self.bridge.lock().leaving_pages.take_webkit(tab) {
            crate::webkit::page::close(tab);
        }
    }

    fn close_leaving_page(&self, tab: &TabId, page: LeavingPage) {
        match page {
            LeavingPage::Webkit => crate::webkit::page::close(tab),
            LeavingPage::Chromium { page, confirmed } => {
                if let Some(engine) = self.engine() {
                    self.close_left_page(tab, page, confirmed, &engine);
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
    }

    impl Closing {
        fn new() -> Closing {
            let world = World::new(1);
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
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while closing.lives() && std::time::Instant::now() < until {
            closing.world.pump();
            std::thread::yield_now();
        }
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
        GiveUp(u64),
        Reopen(usize),
    }

    #[test]
    fn no_order_of_events_closes_a_page_a_window_shows_or_keeps_one_nobody_shows() {
        const LENGTH: u32 = 5;
        let steps: Vec<Step> = (0..2)
            .flat_map(|window| [None, Some(0), Some(1)].map(|tab| Step::Show(window, tab)))
            .chain([0, 1].map(Step::Close))
            .chain([1, 2].map(Step::GiveUp))
            .chain([0, 1].map(Step::Reopen))
            .collect();
        let tab = |index: usize| TabId::new(format!("t{index}"));
        let window = |index: usize| WindowId::new(format!("w{index}"));
        for number in 0..steps.len().pow(LENGTH) {
            let mut book = LeavingPages::default();
            let mut screens = [None, None];
            let mut rest = number;
            let mut path = Vec::new();
            for _ in 0..LENGTH {
                let step = steps[rest % steps.len()];
                rest /= steps.len();
                path.push(step);
                match step {
                    Step::Show(at, shown) => {
                        screens[at] = shown;
                        for (gone, _) in
                            book.show(&window(at), shown.map(tab).into_iter().collect())
                        {
                            assert!(
                                !screens.iter().flatten().any(|on| tab(*on) == gone),
                                "{path:?}"
                            );
                        }
                    }
                    Step::Close(index) => {
                        let kept = book.keep(&tab(index), LeavingPage::Webkit).is_some();
                        assert_eq!(kept, screens.contains(&Some(index)), "{path:?}");
                    }
                    Step::GiveUp(kept) => {
                        book.give_up(kept);
                        assert!(
                            book.leaving.iter().all(|(id, _, _)| *id != kept),
                            "{path:?}"
                        );
                    }
                    Step::Reopen(index) => {
                        book.take_webkit(&tab(index));
                        assert!(
                            book.leaving.iter().all(|(_, left, _)| *left != tab(index)),
                            "{path:?}"
                        );
                    }
                }
                for (_, left, _) in &book.leaving {
                    assert!(
                        screens.iter().flatten().any(|on| tab(*on) == *left),
                        "{path:?}"
                    );
                }
            }
            for at in 0..2 {
                book.show(&window(at), Vec::new());
            }
            assert!(book.leaving.is_empty(), "{path:?}");
        }
    }
}
