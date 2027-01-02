use std::collections::{HashMap, HashSet};

use engine::Services;
use state::history::{MAX_ENTRIES, MAX_VISIT_TIMES};
use state::{BrowserState, ProfileId};

use super::load::acquire_query;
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
                    && state.profiles.contains_key(*profile)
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
            let mut priority = HashMap::new();
            for (rank, window) in shown
                .focus_order
                .iter()
                .chain(shown.window_order.iter().rev())
                .filter_map(|id| shown.windows.get(id))
                .filter(|window| window.kind.has_tabs())
                .enumerate()
            {
                priority.entry(&window.profile_id).or_insert(rank);
            }
            waiting.sort_by_key(|profile| priority.get(profile).copied().unwrap_or(usize::MAX));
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
        let mut unavailable = HashSet::new();
        for profile in self.waiting_history_profiles(&state) {
            if !unavailable.is_empty() && unavailable.contains(&state.engine_profile(profile)) {
                continue;
            }
            let engine = self.engine()?;
            let ticket = acquire_query(&mut self.bridge.lock().history_query)?;
            let Some(load) =
                HistoryLoad::reserve(self, &state, profile, ticket, HistoryLoadState::Pending)
            else {
                continue;
            };
            let Some(profile_dir) = self.service_profile_dir(profile) else {
                unavailable.insert(load.engine.clone());
                load.finish(
                    self,
                    Err(engine::EngineError::failed("history directory unavailable")),
                );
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
