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

impl AppCoordinator {
    pub(crate) fn kept_until_off_screen(&self, tab: &TabId, page: LeavingPage) -> bool {
        let listed = self.store().snapshot().tab(tab.as_str()).is_some();
        let waits = {
            let bridge = self.bridge.lock();
            let closing = bridge.tab_runtime.get(tab).is_some_and(|r| r.closing);
            (!listed || closing)
                && bridge
                    .pages_on_screen
                    .values()
                    .any(|shown| shown.contains(tab))
        };
        if !waits || self.is_shutting_down() {
            return false;
        }
        self.bridge.lock().leaving_pages.push((tab.clone(), page));
        ardia_telemetry::counts::count("closed_pages_kept_until_off_screen");
        let late = tab.clone();
        let timed = self.later_under(
            "ardia-leaving-page",
            crate::counted::token(),
            LEAVES_SCREEN_WITHIN,
            move |me| me.close_leaving_pages(|tab| *tab == late),
        );
        if !timed {
            self.close_leaving_pages(|leaving| leaving == tab);
        }
        true
    }

    pub(crate) fn note_pages_on_screen(&self, window: &WindowId, shown: Vec<TabId>) {
        let on_screen = {
            let mut bridge = self.bridge.lock();
            if shown.is_empty() {
                bridge.pages_on_screen.remove(window);
            } else {
                bridge.pages_on_screen.insert(window.clone(), shown);
            }
            if bridge.leaving_pages.is_empty() {
                return;
            }
            bridge.pages_on_screen.clone()
        };
        self.close_leaving_pages(|tab| !on_screen.values().any(|shown| shown.contains(tab)));
    }

    pub(crate) fn close_leaving_pages(&self, closes: impl Fn(&TabId) -> bool) {
        let gone: Vec<(TabId, LeavingPage)> = self
            .bridge
            .lock()
            .leaving_pages
            .extract_if(.., |(tab, _)| closes(tab))
            .collect();
        for (tab, page) in gone {
            self.close_leaving_page(&tab, page);
        }
    }

    fn close_leaving_page(&self, tab: &TabId, page: LeavingPage) {
        match page {
            LeavingPage::Webkit => self.close_left_webkit_page(tab),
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

    fn close_left_webkit_page(&self, tab: &TabId) {
        let opened_again = self
            .store()
            .snapshot()
            .tab(tab.as_str())
            .is_some_and(|listed| listed.page.has_page());
        if !opened_again {
            crate::webkit::page::close(tab);
        }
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
        assert!(closing.world.app.bridge.lock().leaving_pages.is_empty());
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
}
