use ardia_ui::host::ScreenShareCommand;

use super::*;

impl AppCoordinator {
    pub(crate) fn run_screen_share_command(&self, command: ScreenShareCommand) {
        match command {
            ScreenShareCommand::AnswerRequest {
                tab,
                request,
                source,
            } => self.answer_display_request(&tab, Some(&request), source),
            ScreenShareCommand::RequestRecording => {
                crate::screen_capture::request_screen_recording();
            }
            ScreenShareCommand::StopSharing { capturer, share } => {
                self.stop_sharing(&capturer, &share)
            }
            ScreenShareCommand::ShareInstead {
                capturer,
                share,
                tab,
            } => self.share_instead(&capturer, &share, &tab),
            ScreenShareCommand::DismissBar {
                capturer,
                share,
                tab,
            } => self.dismiss_share_bar(&capturer, &share, &tab),
        }
    }

    fn share_owner(&self, page: EngineTabId) -> Option<TabId> {
        self.state_tab(page).or_else(|| self.popup_target(page))
    }

    pub(super) fn record_tab_share(&self, page: EngineTabId, captured: TabId) {
        let listed = self.state_tab(page);
        let origin = match &listed {
            Some(listed) => self
                .store
                .snapshot()
                .tab(listed.as_str())
                .map(|tab| origin_of(&tab.url))
                .unwrap_or_default(),
            None => self
                .engine()
                .and_then(|engine| engine.tab_info(page).ok())
                .map(|info| origin_of(&info.url))
                .unwrap_or_default(),
        };
        let wrote = {
            let mut bridge = self.bridge.lock();
            let share = &mut bridge.share;
            let tracked = listed.is_some() || share.popups.contains_key(&page);
            let known = share
                .shares
                .get(&page)
                .is_some_and(|held| held.captured == captured);
            if tracked && !known {
                share.next_share_id += 1;
                let id = share.next_share_id;
                share.shares.insert(
                    page,
                    TabShare {
                        id,
                        captured,
                        origin,
                        dismissed: HashSet::new(),
                    },
                );
            }
            tracked && !known
        };
        if wrote {
            self.signal.emit(HostTopics::PAGE);
        }
    }

    pub(super) fn capture_changed(&self, page: EngineTabId, screen: bool) {
        let listed = self.state_tab(page).is_some();
        let (changed, ended) = {
            let mut bridge = self.bridge.lock();
            let share = &mut bridge.share;
            if !listed && !share.popups.contains_key(&page) {
                return;
            }
            let changed = if screen {
                share.capturing.insert(page)
            } else {
                share.capturing.remove(&page)
            };
            let ended = share
                .shares
                .get(&page)
                .filter(|_| changed && !screen)
                .map(|held| held.id);
            self.note_capture_activity(&bridge, screen);
            (changed, ended)
        };
        if let Some(id) = ended {
            self.share_after(SHARE_END_GRACE, move |me| me.end_idle_share(page, id));
        }
        if changed {
            self.signal.emit(HostTopics::PAGE);
        }
    }

    pub(super) fn end_idle_share(&self, page: EngineTabId, ended: u64) {
        let gone = {
            let mut bridge = self.bridge.lock();
            let share = &mut bridge.share;
            let gone = !share.capturing.contains(&page)
                && share.shares.get(&page).is_some_and(|held| held.id == ended);
            if gone {
                share.shares.remove(&page);
            }
            gone
        };
        if gone {
            self.signal.emit(HostTopics::PAGE);
        }
    }

    pub(super) fn share_after(
        &self,
        delay: std::time::Duration,
        job: impl FnOnce(&AppCoordinator) + Send + 'static,
    ) {
        self.later_under("ardia-share-timer", crate::counted::token(), delay, job);
    }

    pub(crate) fn share_bar_for(&self, tab: &TabId) -> Option<(TabId, TabShare)> {
        let state = self.store.snapshot();
        let viewed = state.tab(tab.as_str())?;
        let shareable = viewed.url.starts_with("http:")
            || viewed.url.starts_with("https:")
            || viewed.url.starts_with("file:");
        if !shareable {
            return None;
        }
        let same_profile = |capturer: &TabId| {
            state.tab(capturer.as_str()).is_some_and(|owner| {
                state.engine_profile(&owner.profile_id) == state.engine_profile(&viewed.profile_id)
            })
        };
        let live: Vec<(EngineTabId, TabShare)> = {
            let bridge = self.bridge.lock();
            let share = &bridge.share;
            share
                .shares
                .iter()
                .filter(|(page, held)| {
                    share.capturing.contains(*page) && !held.dismissed.contains(tab)
                })
                .map(|(page, held)| (*page, held.clone()))
                .collect()
        };
        live.into_iter()
            .filter_map(|(page, held)| {
                let listed = self.state_tab(page).is_some();
                self.share_owner(page)
                    .filter(|capturer| same_profile(capturer))
                    .map(|capturer| ((held.captured != *tab, !listed), capturer, held))
            })
            .min_by_key(|(rank, _, _)| *rank)
            .map(|(_, capturer, held)| (capturer, held))
    }

    fn sharing_page(&self, capturer: &TabId, shown: &TabShare) -> Option<EngineTabId> {
        let page = {
            let bridge = self.bridge.lock();
            let share = &bridge.share;
            share
                .shares
                .iter()
                .find(|(page, held)| held.id == shown.id && share.capturing.contains(*page))
                .map(|(page, _)| *page)?
        };
        (self.share_owner(page).as_ref() == Some(capturer)).then_some(page)
    }

    pub(crate) fn stop_sharing(&self, capturer: &TabId, shown: &TabShare) {
        if let (Some(page), Some(engine)) = (self.sharing_page(capturer, shown), self.engine())
            && let Err(problem) = engine.tab_action(page, TabAction::StopCapture)
        {
            log::debug!("{capturer} didn't stop capturing: {problem}");
        }
    }

    pub(crate) fn share_instead(&self, capturer: &TabId, shown: &TabShare, tab: &TabId) {
        if let (Some(page), Some(target), Some(engine)) = (
            self.sharing_page(capturer, shown),
            self.engine_tab(tab),
            self.engine(),
        ) && let Err(problem) = engine.share_tab_instead(target, page)
        {
            log::debug!("{capturer} didn't share {tab} instead: {problem}");
        }
    }

    pub(crate) fn dismiss_share_bar(&self, capturer: &TabId, shown: &TabShare, tab: &TabId) {
        let Some(page) = self.sharing_page(capturer, shown) else {
            return;
        };
        if let Some(held) = self.bridge.lock().share.shares.get_mut(&page)
            && held.id == shown.id
        {
            held.dismissed.insert(tab.clone());
        }
        self.signal.emit(HostTopics::PAGE);
    }

    pub(crate) fn capture_badge_for(
        &self,
        tab: &TabId,
    ) -> Option<ardia_ui::host_data::CaptureBadge> {
        if !self
            .capture_possible
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return None;
        }
        let access = {
            let bridge = self.bridge.lock();
            if bridge.share.shared_tab(tab) {
                return Some(ardia_ui::host_data::CaptureBadge::Screen);
            }
            bridge.runtime(tab).media_access.unwrap_or_default()
        };
        let screen = access.screen || self.shows_popup_screen_capture(tab);
        ardia_ui::host_data::capture_badge(access.camera, access.microphone, screen)
    }

    #[cfg(test)]
    pub(super) fn shared_tab(&self, tab: &TabId) -> bool {
        self.bridge.lock().share.shared_tab(tab)
    }
}

impl ShareState {
    fn shared_tab(&self, tab: &TabId) -> bool {
        self.shares
            .iter()
            .any(|(page, held)| self.capturing.contains(page) && held.captured == *tab)
    }
}
