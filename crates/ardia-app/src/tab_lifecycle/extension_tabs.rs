use std::sync::Arc;

use ardia_engine::{BrowserEngine, EngineTabId, TabCommand};
use ardia_state::model::PageKind;
use ardia_state::tabs::Tab;
use ardia_state::windows::BrowserWindow;
use ardia_state::{BrowserState, TabId};

use super::{is_web_page, restored_lazily};
use crate::coordinator::AppCoordinator;

const RESTORES_PER_PASS: usize = 4;

impl AppCoordinator {
    pub(crate) fn start_listing_restored_tabs(&self) {
        self.bridge.lock().lifecycle.lists_restored_tabs = true;
        self.mark_dirty();
    }

    pub(crate) fn list_restored_tabs(
        &self,
        state: &BrowserState,
        window: &BrowserWindow,
        shown: &[TabId],
        engine: &Arc<dyn BrowserEngine>,
    ) {
        let started_listing = self.bridge.lock().lifecycle.lists_restored_tabs;
        if !started_listing || self.leaves_tabs_unloaded() {
            return;
        }
        let mut started = 0;
        for tab in window.tab_ids.iter().filter(|tab| !shown.contains(tab)) {
            if started == RESTORES_PER_PASS {
                return;
            }
            let Some(listed) = state.tab(tab.as_str()) else {
                continue;
            };
            if listed.window_id != window.id || !self.can_list_restored_tab(state, listed) {
                continue;
            }
            self.bridge
                .lock()
                .lifecycle
                .listed_restored_tabs
                .insert(tab.clone());
            if self.restore_saved_history(listed, tab, engine) {
                started += 1;
            }
        }
    }

    fn can_list_restored_tab(&self, state: &BrowserState, listed: &Tab) -> bool {
        if !restored_lazily(listed)
            || !is_web_page(&listed.url)
            || listed.is_incognito()
            || listed.live.navigation.is_some()
            || listed.page.pending_restore().is_some()
        {
            return false;
        }
        {
            let bridge = self.bridge.lock();
            let runtime = bridge.runtime(&listed.id);
            if bridge.lifecycle.listed_restored_tabs.contains(&listed.id)
                || bridge.tabs.by_left(&listed.id).is_some()
                || runtime.engine.pending_restore.is_some()
                || runtime.closing
            {
                return false;
            }
        }
        self.engine_profile(&listed.profile_id).is_some()
            && self.has_enabled_extension(&listed.profile_id)
            && !self.strip_is_empty(state, &listed.window_id, &listed.profile_id)
            && self.blocker_ready_for_page(&listed.profile_id)
    }

    fn has_enabled_extension(&self, profile: &ardia_state::ProfileId) -> bool {
        let known = self
            .bridge
            .lock()
            .extension_lists
            .get(profile)
            .map(|items| items.iter().any(|(item, _)| item.enabled));
        if known.is_none() {
            self.fetch_extensions(profile);
        }
        known.unwrap_or_default()
    }

    pub(crate) fn lists_without_loading(&self, tab: &TabId) -> bool {
        self.bridge
            .lock()
            .lifecycle
            .listed_restored_tabs
            .contains(tab)
    }

    pub(crate) fn note_listed_unloaded(&self, tab: &TabId) {
        self.bridge.lock().runtime_mut(tab).engine.unloaded = true;
    }

    pub(crate) fn stays_unloaded(&self, tab: &TabId) -> bool {
        let unloaded = self.bridge.lock().runtime(tab).engine.unloaded;
        unloaded
            && self.store().read(|state| {
                state
                    .tab(tab.as_str())
                    .is_some_and(|listed| listed.page.kind == PageKind::Idle)
            })
    }

    pub(crate) fn load_if_listed_unloaded(
        &self,
        tab: &TabId,
        engine_tab: EngineTabId,
        engine: &dyn BrowserEngine,
    ) {
        let unloaded = std::mem::take(&mut self.bridge.lock().runtime_mut(tab).engine.unloaded);
        if unloaded && let Err(problem) = engine.tab_command(engine_tab, TabCommand::LoadIfNeeded) {
            log::debug!("{tab} couldn't load its restored page: {problem}");
        }
    }
}
