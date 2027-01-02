use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::Instant;

use state::{BrowserState, ProfileId};

use super::load::{HistoryLoadState, is_history_load_due};
use crate::coordinator::AppCoordinator;

pub(super) struct ActiveHistoryQuery {
    app: Weak<AppCoordinator>,
    profile: ProfileId,
    ticket: Arc<()>,
    token: Option<Arc<()>>,
}

impl ActiveHistoryQuery {
    pub(super) fn new(
        app: Weak<AppCoordinator>,
        profile: ProfileId,
        ticket: Arc<()>,
        token: Arc<()>,
    ) -> Self {
        Self {
            app,
            profile,
            ticket,
            token: Some(token),
        }
    }

    pub(super) fn release_in(&mut self, bridge: &mut crate::coordinator::Bridge) -> bool {
        self.token
            .take()
            .is_some_and(|token| bridge.history_query.release(&token))
    }
}

impl Drop for ActiveHistoryQuery {
    fn drop(&mut self) {
        let Some(token) = self.token.take() else {
            return;
        };
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let state = app.store.snapshot();
        let now = app.clock_now();
        let wake = {
            let mut bridge = app.bridge.lock();
            if bridge
                .history_loaded
                .get(&self.profile)
                .is_some_and(|load| load.owns(&self.ticket))
            {
                bridge.history_loaded.remove(&self.profile);
            }
            bridge.history_query.release(&token)
                && !app.is_shutting_down()
                && has_waiting_history_profile(&mut bridge, &state, now)
        };
        if wake {
            app.wake();
        }
    }
}

pub(super) fn ordered_history_profiles(
    state: &BrowserState,
    shown_profiles: &[ProfileId],
) -> Vec<ProfileId> {
    let mut seen = HashSet::with_capacity(state.profile_order.len());
    let mut ordered = Vec::with_capacity(state.profile_order.len());
    for profile in shown_profiles.iter().chain(state.profile_order.iter()) {
        if !profile.is_incognito()
            && state.profiles.contains_key(profile)
            && seen.insert(profile.clone())
        {
            ordered.push(profile.clone());
        }
    }
    ordered
}

pub(super) fn mark_shared_engine_ready(
    bridge: &mut crate::coordinator::Bridge,
    state: &BrowserState,
    engine: &str,
) {
    for owner in state.profile_order.iter() {
        if owner.is_incognito()
            || state.engine_profile(owner) != engine
            || bridge.profiles.engine_of(owner).is_none()
        {
            continue;
        }
        if !matches!(
            bridge.history_loaded.get(owner),
            Some(
                HistoryLoadState::Ready
                    | HistoryLoadState::Pending(_)
                    | HistoryLoadState::Carrying { .. }
            )
        ) {
            bridge
                .history_loaded
                .insert(owner.clone(), HistoryLoadState::Ready);
        }
    }
}

pub(super) fn share_history_retries(bridge: &mut crate::coordinator::Bridge, state: &BrowserState) {
    let bound = |owner: &ProfileId| {
        !owner.is_incognito()
            && state.profiles.contains_key(owner)
            && bridge.profiles.engine_of(owner).is_some()
    };
    let mut retries = HashMap::new();
    for (owner, load) in &bridge.history_loaded {
        if let HistoryLoadState::RetryAt(at) = load
            && bound(owner)
        {
            let deadline = retries.entry(state.engine_profile(owner)).or_insert(*at);
            *deadline = (*deadline).max(*at);
        }
    }
    if retries.is_empty() {
        return;
    }
    for owner in state.profile_order.iter().filter(|owner| bound(owner)) {
        if let Some(&at) = retries.get(&state.engine_profile(owner)) {
            match bridge.history_loaded.get_mut(owner) {
                None => {
                    bridge
                        .history_loaded
                        .insert(owner.clone(), HistoryLoadState::RetryAt(at));
                }
                Some(HistoryLoadState::RetryAt(current)) => *current = at,
                _ => {}
            }
        }
    }
}

pub(super) fn has_waiting_history_profile(
    bridge: &mut crate::coordinator::Bridge,
    state: &BrowserState,
    now: Instant,
) -> bool {
    share_history_retries(bridge, state);
    state.profile_order.iter().any(|profile| {
        !profile.is_incognito()
            && state.profiles.contains_key(profile)
            && bridge.profiles.engine_of(profile).is_some()
            && is_history_load_due(bridge.history_loaded.get(profile), now)
    })
}
