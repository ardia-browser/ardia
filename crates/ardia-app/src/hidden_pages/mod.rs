pub(crate) mod area;

use area::{Measured, Next, PageArea};

use crate::coordinator::AppCoordinator;

impl AppCoordinator {
    pub(crate) fn follow_window_pages(
        &self,
        state: &ardia_state::BrowserState,
        window: &ardia_state::windows::BrowserWindow,
        engine_window: ardia_engine::EngineWindowId,
    ) {
        let peek = state
            .shown_peek(window.id.as_str())
            .map(|peek| peek.tab_id.clone());
        let shown: Vec<ardia_engine::EngineTabId> = crate::reconcile::shown_tabs(state, window)
            .iter()
            .filter(|tab| Some(*tab) != peek.as_ref())
            .filter_map(|tab| self.engine_tab(tab))
            .collect();
        self.follow_shown_pages(engine_window, &shown);
        self.tell_page_area(state, window, engine_window);
    }

    pub(crate) fn take_page_slots(
        &self,
        window: ardia_state::WindowId,
        frames: Vec<(ardia_state::TabId, ardia_engine::Rect)>,
        holes: Vec<(ardia_state::TabId, ardia_engine::PageHole)>,
    ) {
        if self.store.snapshot().window(window.as_str()).is_none() {
            return;
        }
        let holes = if crate::popup_host::needs_page_holes(self.backend()) {
            holes
        } else {
            Vec::new()
        };
        let mut bridge = self.bridge.lock();
        if self.is_shutting_down() && !bridge.asks_in(&frames) {
            return;
        }
        let same_holes = bridge
            .page_holes
            .get(&window)
            .map_or(holes.is_empty(), |known| known == &holes);
        if bridge.page_slots.get(&window) == Some(&frames) && same_holes {
            return;
        }
        bridge.page_slots.insert(window.clone(), frames);
        if holes.is_empty() {
            bridge.page_holes.remove(&window);
        } else {
            bridge.page_holes.insert(window, holes);
        }
        drop(bridge);
        self.mark_dirty();
    }

    pub(crate) fn measure_page_area(
        &self,
        window: ardia_state::WindowId,
        area: ardia_engine::Rect,
        scale: f64,
    ) {
        if self.is_shutting_down() || self.store.snapshot().window(window.as_str()).is_none() {
            return;
        }
        let Some(area) = Measured::new(area, scale) else {
            return;
        };
        let now = self.clock_now();
        let mut bridge = self.bridge.lock();
        let Some(known) = bridge.page_areas.get_mut(&window) else {
            bridge.page_areas.insert(window, PageArea::new(area, now));
            drop(bridge);
            return self.mark_dirty();
        };
        let changed = known.measure(area, now);
        drop(bridge);
        if changed {
            self.wait_for_page_area(&window, area::SETTLES_AFTER);
        }
    }

    fn tell_page_area(
        &self,
        state: &ardia_state::BrowserState,
        window: &ardia_state::windows::BrowserWindow,
        engine_window: ardia_engine::EngineWindowId,
    ) {
        let peek = window.chrome.peek.as_ref().map(|peek| peek.tab_id.clone());
        let window = &window.id;
        if !self.bridge.lock().page_areas.contains_key(window) {
            return;
        }
        let mut keep: Vec<ardia_engine::EngineTabId> = state
            .splits
            .values()
            .filter(|split| &split.window_id == window)
            .flat_map(|split| split.tab_ids())
            .chain(peek)
            .filter_map(|tab| self.engine_tab(&tab))
            .collect();
        keep.sort_unstable();
        let next = self
            .bridge
            .lock()
            .page_areas
            .get(window)
            .map(|area| area.next(engine_window, &keep, self.clock_now()));
        let area = match next {
            Some(Next::Tell(area)) => area,
            Some(Next::Wait(left)) => return self.wait_for_page_area(window, left),
            Some(Next::Settled) | None => return,
        };
        let Some(engine) = self.engine() else {
            return;
        };
        match engine.window_command(
            engine_window,
            ardia_engine::WindowCommand::SetPageArea {
                width: area.width,
                height: area.height,
                width_dip: area.width_dip,
                height_dip: area.height_dip,
                keep: keep.clone(),
            },
        ) {
            Ok(()) | Err(ardia_engine::EngineError::Unsupported(_)) => {
                if let Some(known) = self.bridge.lock().page_areas.get_mut(window) {
                    known.told(engine_window, area, keep);
                }
            }
            Err(problem) => log::debug!("{window}'s hidden pages kept their size: {problem}"),
        }
    }

    fn wait_for_page_area(&self, window: &ardia_state::WindowId, left: std::time::Duration) {
        {
            let mut bridge = self.bridge.lock();
            let Some(area) = bridge.page_areas.get_mut(window) else {
                return;
            };
            if std::mem::replace(&mut area.waiting, true) {
                return;
            }
        }
        let waiting = window.clone();
        let rested = move |coordinator: &AppCoordinator| {
            if let Some(area) = coordinator.bridge.lock().page_areas.get_mut(&waiting) {
                area.waiting = false;
            }
            if !coordinator.is_shutting_down() {
                coordinator.mark_dirty();
            }
        };
        let started = self.later_under("ardia-page-area", crate::counted::token(), left, rested);
        if !started && let Some(area) = self.bridge.lock().page_areas.get_mut(window) {
            area.waiting = false;
        }
    }

    pub(crate) fn strip_is_empty(
        &self,
        state: &ardia_state::BrowserState,
        window: &ardia_state::WindowId,
        profile: &ardia_state::ProfileId,
    ) -> bool {
        let bridge = self.bridge.lock();
        !bridge.tabs.iter().any(|(tab, _)| {
            bridge.tab_home(tab) == Some(window)
                && state
                    .tab(tab.as_str())
                    .is_some_and(|listed| &listed.profile_id == profile)
        })
    }
}
