use ardia_state::tabs::Tab;

use super::*;

pub(crate) struct PreparedLaunch {
    window: WindowId,
    tab: TabId,
    profile: ProfileId,
    generation: u64,
    epoch: Option<u64>,
    navigation: Option<u64>,
    request: OpenTab,
    restored: bool,
}

impl AppCoordinator {
    pub(super) fn primary_tabs_released(
        &self,
        has_primary: bool,
        primary_tabs: Option<WindowTabs>,
    ) -> bool {
        match primary_tabs {
            Some(WindowTabs::Started | WindowTabs::Unreachable) => true,
            None if !has_primary => true,
            _ => self.primary_hold_ran_out(),
        }
    }

    fn primary_hold_ran_out(&self) -> bool {
        let (since, first) = {
            let mut held = self.first_window_hold_since.lock();
            let first = held.is_none();
            (*held.get_or_insert_with(std::time::Instant::now), first)
        };
        if first {
            self.later_under(
                "first-window-hold",
                crate::counted::token(),
                PRIMARY_TABS_HOLD,
                |coordinator| coordinator.mark_dirty(),
            );
        }
        let ran_out = since.elapsed() >= PRIMARY_TABS_HOLD;
        if ran_out {
            log::warn!(
                "the first window's tabs didn't start within {} ms; opening the other windows",
                PRIMARY_TABS_HOLD.as_millis()
            );
        }
        ran_out
    }

    pub(super) fn opening_first_window(&self) -> bool {
        self.shows_windows_before_tabs
            .load(std::sync::atomic::Ordering::Acquire)
            && !self
                .first_window_tabs_shown
                .load(std::sync::atomic::Ordering::Acquire)
            && self.bridge.lock().gpui_requested.is_empty()
    }

    pub(super) fn finish_loaded_profile(&self, profile: &ProfileId, id: EngineProfileId) {
        let finish = |app: &AppCoordinator, profile: &ProfileId| {
            app.watch_chromium_groups(profile);
            app.note_profile_loaded(profile);
            app.note_profile_reloaded(profile);
            app.page_icons_profile_opened();
            if !profile.is_incognito() {
                #[cfg(target_os = "macos")]
                app.fetch_extensions(profile);
                app.push_memory_saver();
            }
            app.wake_lifecycle();
        };
        if self.opening_first_window() {
            let profile = profile.clone();
            self.after_first_windows(move |app| {
                if app.engine_profile(&profile) == Some(id) {
                    finish(app, &profile);
                }
            });
        } else {
            finish(self, profile);
        }
    }

    pub(crate) fn launch_candidate(
        &self,
        state: &BrowserState,
        window: &WindowId,
        tab: &Tab,
    ) -> Option<String> {
        if !matches!(
            state.window(window.as_str())?.kind,
            WindowKind::Main | WindowKind::LittleArdia
        ) || tab.window_id != *window
            || tab.is_incognito()
            || tab.live.peek
            || tab.live.engine_tab_id.is_some()
            || !matches!(tab.page.kind, PageKind::Idle | PageKind::Loaded)
            || tab.page.pending_restore().is_some()
            || self.page_engine_of(state, &tab.id) != PageEngine::Chromium
        {
            return None;
        }
        let target = tab.live.navigation.as_deref().unwrap_or(&tab.url);
        if !crate::links::is_web_link(target) {
            return None;
        }
        let bridge = self.bridge.lock();
        let runtime = bridge.runtime(&tab.id);
        if runtime.engine.pending_restore.is_some()
            || runtime.closing
            || bridge.placeholders.get(window) == Some(&tab.id)
            || bridge.tab_bindings.contains_key(&tab.id)
            || bridge.tabs.by_left(&tab.id).is_some()
        {
            return None;
        }
        Some(engine_restore_url(target))
    }

    pub(super) fn prepare_launch_tab(
        &self,
        state: &BrowserState,
        window: &WindowId,
        engine: &Arc<dyn BrowserEngine>,
    ) {
        {
            let bridge = self.bridge.lock();
            if bridge.prepared_launch.is_some()
                || bridge.gpui_requested.contains(window)
                || bridge.windows.by_left(window).is_some()
            {
                return;
            }
        }
        if self.links_wait_on_hooks() {
            return;
        }
        let Some(tab) = state.active_tab(window.as_str()) else {
            return;
        };
        let Some(url) = self.launch_candidate(state, window, tab) else {
            return;
        };
        let Some(profile) = self.resolve_profile(&tab.profile_id) else {
            return;
        };
        if !self.launch_blocker_ready(profile) {
            return;
        }
        let Ok(history) = self.launch_history(tab, engine.as_ref()) else {
            return;
        };
        let request = OpenTab {
            url,
            profile,
            foreground: false,
            container: tab.container_id.as_ref().map(ToString::to_string),
        };
        if self.engine_profile(&tab.profile_id) == Some(profile)
            && matches!(
                engine.prepare_launch_tab(&request, history.as_deref()),
                Ok(true)
            )
        {
            let mut bridge = self.bridge.lock();
            bridge.prepared_launch = Some(PreparedLaunch {
                window: window.clone(),
                tab: tab.id.clone(),
                profile: tab.profile_id.clone(),
                generation: tab.profile_generation,
                epoch: bridge.profiles.epoch(profile),
                navigation: tab.page.navigation_seq(),
                request,
                restored: history.is_some(),
            });
        }
    }

    pub(crate) fn attach_prepared_page(&self, window: &WindowId) {
        if self
            .bridge
            .lock()
            .prepared_launch
            .as_ref()
            .is_none_or(|prepared| prepared.window != *window)
        {
            return;
        }
        let state = self.store().snapshot();
        if let Some(engine_window) = self.engine_window(window)
            && let Some(tab) = state.active_tab(window.as_str())
            && let Some(profile) = self.engine_profile(&tab.profile_id)
            && let Some(engine) = self.engine()
        {
            self.adopt_launch_tab(&state, tab, engine_window, profile, &engine);
        }
    }

    pub(super) fn adopt_launch_tab(
        &self,
        state: &BrowserState,
        tab: &Tab,
        window: EngineWindowId,
        profile: EngineProfileId,
        engine: &Arc<dyn BrowserEngine>,
    ) -> Option<EngineTabId> {
        let prepared = {
            let mut bridge = self.bridge.lock();
            let prepared = bridge.prepared_launch.as_ref()?;
            if prepared.tab != tab.id {
                return None;
            }
            bridge.prepared_launch.take()?
        };
        let request = &prepared.request;
        let epoch = self.bridge.lock().profiles.epoch(profile);
        let same = prepared.profile == tab.profile_id
            && prepared.generation == tab.profile_generation
            && prepared.epoch == epoch
            && request.profile == profile
            && request.container.as_deref() == tab.container_id.as_ref().map(|id| id.as_str())
            && prepared.navigation == tab.page.navigation_seq()
            && primary_browser_window(state).as_ref() == Some(&prepared.window)
            && state
                .active_tab(prepared.window.as_str())
                .is_some_and(|active| active.id == tab.id)
            && self.launch_candidate(state, &prepared.window, tab).as_ref() == Some(&request.url);
        if same && let Ok(Some(id)) = engine.adopt_launch_tab(window, request) {
            self.bind_tab_in(&tab.id, id, &prepared.window, Some(profile));
            if prepared.restored {
                ardia_telemetry::counts::count(crate::saved_history::LAUNCH_HISTORY_RESTORED);
            } else {
                self.note_page_opened(tab);
            }
            self.tag_for_restore(&tab.id, id, &tab.profile_id, engine);
            return Some(id);
        }
        let _ = engine.discard_launch_tab(request.profile);
        None
    }

    pub(crate) fn discard_launch_tab(&self) {
        let prepared = self.bridge.lock().prepared_launch.take();
        if let Some(prepared) = prepared
            && let Some(engine) = self.engine()
        {
            let _ = engine.discard_launch_tab(prepared.request.profile);
        }
    }
}
