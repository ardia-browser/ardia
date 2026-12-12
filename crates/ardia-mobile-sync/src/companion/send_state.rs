use super::state::{Companion, CompanionError};
use super::view::live_profiles;
use ardia_sync_merge::{ScopeState, pull_settled};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SendState {
    Published,
    Queued,
    MissingSpace,
    Oversized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SendPublished {
    pub published: bool,
    pub state: SendState,
}

fn record_published(state: Option<&ScopeState>, key: &str) -> bool {
    let Some(state) = state else { return false };
    let Some(record) = state.records.get(key) else {
        return false;
    };
    !state.outbox.iter().any(|op| op.k == key)
        && !state
            .journal
            .iter()
            .flatten()
            .any(|f| f.ops.iter().any(|op| op.k == key))
        && state.skipped_oversized.get(key) != Some(&record.h)
}

impl Companion {
    pub fn send_published(&self, key: &str) -> Result<SendPublished, CompanionError> {
        let c = self.state().ok_or(CompanionError::NotLoaded)?;
        let key = format!("send:{key}");
        let answer = |published: bool, state: SendState| Ok(SendPublished { published, state });
        if let Some(queued) = c.sends.iter().find(|s| s.key == key) {
            let state = c.scopes.get(&queued.scope);
            if record_published(state, &key) {
                return answer(true, SendState::Published);
            }
            if let Some(state) = state
                && let Some(record) = state.records.get(&key)
                && state.skipped_oversized.get(&key) == Some(&record.h)
            {
                return answer(false, SendState::Oversized);
            }
            let profile = queued.scope.strip_prefix("p:");
            let app = c.scopes.get("app");
            if let (Some(profile), Some(app)) = (profile, app)
                && c.pulled.get("app").copied().unwrap_or(false)
                && pull_settled(app)
                && !live_profiles(Some(app)).contains_key(profile)
            {
                return answer(false, SendState::MissingSpace);
            }
            return answer(false, SendState::Queued);
        }
        let published = c.scopes.values().any(|s| record_published(Some(s), &key));
        answer(
            published,
            if published {
                SendState::Published
            } else {
                SendState::Queued
            },
        )
    }
}
