use std::collections::HashMap;
use std::sync::Arc;

use engine::Services;
use state::history::{MAX_ENTRIES, MAX_VISIT_TIMES};
use state::store::ReplaceLibraryOutcome;
use state::{BrowserState, ProfileId};

use super::{HistoryLoad, HistoryLoadState, build_history};
use crate::coordinator::AppCoordinator;

impl AppCoordinator {
    pub(crate) fn invalidate_engine_history(&self) {
        self.bridge
            .lock()
            .history_loaded
            .retain(|_, state| matches!(state, HistoryLoadState::Carrying { .. }));
    }

    pub(crate) fn reload_engine_history(&self, profile: &ProfileId) {
        let state = self.store.snapshot();
        let engine = state.engine_profile(profile);
        self.bridge.lock().history_loaded.retain(|owner, load| {
            matches!(load, HistoryLoadState::Carrying { .. })
                || state.engine_profile(owner) != engine
        });
        self.wake();
    }

    fn waiting_history_profiles<'a>(&self, state: &'a BrowserState) -> Vec<&'a ProfileId> {
        let mut bridge = self.bridge.lock();
        let mut waiting: Vec<_> = state
            .profile_order
            .iter()
            .filter(|profile| {
                !profile.is_incognito()
                    && HistoryLoad::can_start(self, bridge.history_loaded.get(*profile))
                    && bridge.profiles.engine_of(profile).is_some()
            })
            .collect();
        if waiting.is_empty() {
            return waiting;
        }

        let mut folders = HashMap::new();
        for (owner, load) in &bridge.history_loaded {
            if !state.profiles.contains_key(owner) || bridge.profiles.engine_of(owner).is_none() {
                continue;
            }
            let retry = match load {
                HistoryLoadState::Ready => None,
                HistoryLoadState::RetryAt(at) if self.clock_now() < *at => Some(*at),
                _ => continue,
            };
            folders.insert(state.engine_profile(owner), retry);
        }
        waiting.retain(|profile| {
            let Some(retry) = folders.get(&state.engine_profile(profile)) else {
                return true;
            };
            let load = retry.map_or(HistoryLoadState::Ready, HistoryLoadState::RetryAt);
            bridge.history_loaded.insert((*profile).clone(), load);
            false
        });
        if bridge.history_query.strong_count() != 0 {
            return Vec::new();
        }
        drop(bridge);
        if waiting.len() > 1 {
            let shown = self.shown_state();
            let focused =
                crate::menu_bridge::focused_window(&shown).and_then(|id| shown.window(id.as_str()));
            waiting.sort_by_key(|profile| {
                let active = focused.is_some_and(|window| window.profile_id == **profile);
                let visible = shown
                    .windows
                    .values()
                    .any(|window| window.kind.has_tabs() && window.profile_id == **profile);
                (!active, !visible)
            });
        }
        waiting
    }

    pub(crate) fn load_engine_history(&self) {
        let Some(mut query) = self.next_history_load() else {
            return;
        };
        let me = self.weak();
        self.spawn(async move {
            loop {
                query.await;
                let Some(next) = me.upgrade().and_then(|app| app.next_history_load()) else {
                    return;
                };
                query = next;
            }
        });
    }

    fn next_history_load(&self) -> Option<impl Future<Output = ()> + use<>> {
        if self.is_shutting_down() {
            return None;
        }
        let state = self.store.snapshot();
        for profile in self.waiting_history_profiles(&state) {
            let Some(load) = HistoryLoad::begin(self, &state, profile) else {
                continue;
            };
            self.bridge.lock().history_query = Arc::downgrade(&load.ticket);
            let (Some(engine), Some(profile_dir)) =
                (self.engine(), self.service_profile_dir(profile))
            else {
                load.finish(self, Ok(ReplaceLibraryOutcome::MissingProfile));
                continue;
            };
            let expected = state.history_of(profile).cloned();
            let watch = Services::new(engine.as_ref(), &profile_dir)
                .history()
                .watch();
            let query = Services::new(engine.as_ref(), &profile_dir)
                .history()
                .query_raw(MAX_ENTRIES as u32, MAX_VISIT_TIMES as u32);
            let me = self.weak();
            return Some(async move {
                let _ = watch.await;
                let answer = query.await;
                if !me.upgrade().is_some_and(|me| load.current(&me)) {
                    return;
                }
                let result = match answer {
                    Ok(raw) => {
                        load.apply(&me, move |base| build_history(raw, base), expected)
                            .await
                    }
                    Err(problem) => Err(problem),
                };
                if let Some(me) = me.upgrade() {
                    load.finish(&me, result);
                }
            });
        }
        None
    }
}
