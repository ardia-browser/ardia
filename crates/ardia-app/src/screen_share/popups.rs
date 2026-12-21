use super::*;

impl AppCoordinator {
    pub(crate) fn note_share_popup(
        &self,
        popup: EngineTabId,
        home: EngineWindowId,
        opener: Option<EngineTabId>,
    ) {
        let profile = self
            .engine()
            .and_then(|engine| engine.tab_info(popup).ok())
            .and_then(|info| info.profile);
        self.bridge.lock().share.popups.insert(
            popup,
            PopupOrigin {
                home,
                opener,
                profile,
            },
        );
    }

    pub(super) fn forget_share_page(&self, page: EngineTabId) {
        {
            let mut bridge = self.bridge.lock();
            let share = &mut bridge.share;
            let popup = share.popups.remove(&page).is_some();
            let held = share.shares.remove(&page).is_some();
            let capturing = share.capturing.remove(&page);
            if capturing {
                self.note_capture_activity(&bridge, false);
            }
            if !(popup || held || capturing) {
                return;
            }
        }
        self.signal.emit(HostTopics::PAGE);
    }

    pub(super) fn popup_target(&self, popup: EngineTabId) -> Option<TabId> {
        let mut origin = self.bridge.lock().share.popups.get(&popup).copied()?;
        for _ in 0..MAX_POPUP_NESTING {
            let Some(opener) = origin.opener else {
                break;
            };
            if let Some(listed) = self.state_tab(opener) {
                let home = self
                    .window_of(&listed)
                    .and_then(|window| self.engine_window(&window));
                if home == Some(origin.home) && shown_in_its_window(&self.store.snapshot(), &listed)
                {
                    return Some(listed);
                }
                break;
            }
            match self.bridge.lock().share.popups.get(&opener).copied() {
                Some(outer) => origin = outer,
                None => break,
            }
        }
        let window = self.state_window(origin.home)?;
        let state = self.store.snapshot();
        let active = state.active_tab(window.as_str())?;
        let chromium = self.page_engine_of(&state, &active.id) == PageEngine::Chromium
            && shown_in_its_window(&state, &active.id);
        let same_profile = origin.profile.is_none_or(|profile| {
            self.bridge.lock().profiles.engine_of(&active.profile_id) == Some(profile)
        });
        (chromium && same_profile).then(|| active.id.clone())
    }

    pub(crate) fn shows_popup_screen_capture(&self, tab: &TabId) -> bool {
        let capturing: Vec<EngineTabId> = {
            let bridge = self.bridge.lock();
            bridge.share.capturing.iter().copied().collect()
        };
        capturing.into_iter().any(|page| {
            self.state_tab(page).is_none() && self.popup_target(page).as_ref() == Some(tab)
        })
    }
}
