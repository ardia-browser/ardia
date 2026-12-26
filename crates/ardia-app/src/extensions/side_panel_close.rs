use ardia_state::{TabId, WindowId};

use crate::coordinator::AppCoordinator;

impl AppCoordinator {
    pub(crate) fn close_side_panel_on_tab(&self, window: &WindowId) {
        let shown = {
            let bridge = self.bridge.lock();
            bridge
                .side_panels
                .get(window)
                .filter(|entry| !entry.hidden)
                .and_then(|entry| entry.tab.clone())
        };
        self.close_side_panel_on(window, shown.or_else(|| self.shown_tab(window)));
    }

    pub(super) fn close_side_panel_on(&self, window: &WindowId, tab: Option<TabId>) {
        let tab = tab.or_else(|| {
            self.bridge
                .lock()
                .side_panels
                .get(window)
                .and_then(|entry| entry.tab.clone())
        });
        let per_tab = tab
            .as_ref()
            .is_some_and(|tab| self.panel_turned_on_per_tab(window, tab));
        let others = {
            let state = self.store.snapshot();
            let mut bridge = self.bridge.lock();
            let Some(entry) = bridge.side_panels.get_mut(window) else {
                return;
            };
            let Some(tab) = tab else {
                drop(bridge);
                self.shut_side_panel(window);
                return;
            };
            let live = |id: &TabId| {
                state
                    .tab(id.as_str())
                    .is_some_and(|t| &t.window_id == window)
            };
            if !per_tab
                && let Some(card) = entry.cards.iter().find(|card| card.owners.contains(&tab))
            {
                entry
                    .closed_pages
                    .entry(card.url.clone())
                    .or_default()
                    .insert(tab.clone());
            }
            entry.shown_tabs.remove(&tab);
            entry.pages_before_reopen.remove(&tab);
            entry.closed_tabs.insert(tab);
            let shows_closed_page = |id: &TabId| {
                entry.cards.iter().any(|card| {
                    card.owners.contains(id) && entry.closed_pages.contains_key(&card.url)
                })
            };
            entry
                .shown_tabs
                .iter()
                .any(|id| live(id) && !shows_closed_page(id))
        };
        if others {
            self.hide_side_panel(window);
        } else {
            self.shut_side_panel(window);
        }
    }

    pub(super) fn renew_side_panel_if_closed(&self, window: &WindowId, tab: &TabId) {
        let Some(extension_id) = self
            .bridge
            .lock()
            .side_panels
            .get(window)
            .map(|entry| entry.extension_id.clone())
        else {
            return;
        };
        let url = self
            .engine_tab(tab)
            .zip(self.engine())
            .and_then(|(engine_tab, engine)| engine.side_panel_url(engine_tab, &extension_id).ok())
            .flatten();
        if let Some(entry) = self.bridge.lock().side_panels.get_mut(window)
            && (entry.closed_tabs.contains(tab)
                || url.is_some_and(|url| entry.closed_pages.contains_key(&url)))
        {
            let pages = entry.cards.iter().map(|card| card.engine_tab).collect();
            entry.pages_before_reopen.insert(tab.clone(), pages);
        }
    }

    fn panel_turned_on_per_tab(&self, window: &WindowId, closing: &TabId) -> bool {
        let Some(extension_id) = self
            .bridge
            .lock()
            .side_panels
            .get(window)
            .map(|entry| entry.extension_id.clone())
        else {
            return false;
        };
        let Some(engine) = self.engine() else {
            return false;
        };
        let profile = self.engine_profile_of(closing);
        let state = self.shown_state();
        state
            .tabs
            .values()
            .filter(|tab| &tab.window_id == window && &tab.id != closing)
            .filter(|tab| self.engine_profile_of(&tab.id) == profile)
            .filter_map(|tab| self.engine_tab(&tab.id))
            .any(
                |engine_tab| match engine.side_panel_url(engine_tab, &extension_id) {
                    Ok(url) => url.is_none_or(|url| !url.starts_with("chrome-extension://")),
                    Err(_) => false,
                },
            )
    }
}
