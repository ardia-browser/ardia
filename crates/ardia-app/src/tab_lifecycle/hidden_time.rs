use std::sync::LazyLock;
use std::time::Instant;

use ardia_state::TabId;
use ardia_state::model::Millis;
use ardia_state::tabs::Tab;

use super::{LifecycleBook, RECENTLY_AUDIBLE_MS, SleepVeto, UNUSED_SWEEP_MS};

static LAUNCHED: LazyLock<(Millis, Instant)> =
    LazyLock::new(|| (ardia_state::store::now_ms(), Instant::now()));

pub(crate) fn lifecycle_now() -> Millis {
    let launched = *LAUNCHED;
    steady_time(launched, Instant::now())
}

pub(super) fn steady_time((wall, started): (Millis, Instant), at: Instant) -> Millis {
    wall.saturating_add(at.saturating_duration_since(started).as_millis() as Millis)
}

fn unused_retry_ms(veto: Option<SleepVeto>, refusals: Millis) -> Millis {
    match veto {
        Some(SleepVeto::RecentlyAudible) if refusals == 0 => RECENTLY_AUDIBLE_MS,
        Some(SleepVeto::RecentlySeen) => UNUSED_SWEEP_MS,
        _ => UNUSED_SWEEP_MS * (refusals + 1).min(3),
    }
}

impl LifecycleBook {
    pub(crate) fn note_page_opened(&mut self, tab: &TabId) {
        self.seen_at.insert(tab.clone(), lifecycle_now());
    }

    pub(super) fn last_seen(&self, tab: &Tab, now: Millis) -> Millis {
        let seen = self.seen_at.get(&tab.id).copied();
        seen.unwrap_or(tab.last_active_at).min(now)
    }

    pub(super) fn unused_ask_again(&self, tab: &TabId) -> Millis {
        self.unused_refused.get(tab).map_or(0, |(at, _)| *at)
    }

    pub(super) fn note_unused_refusal(&mut self, tab: TabId, veto: Option<SleepVeto>, now: Millis) {
        if veto == Some(SleepVeto::RecentlySeen) && self.unused_refused.contains_key(&tab) {
            self.seen_at.insert(tab.clone(), now);
        }
        let (ask_again_at, refusals) = self.unused_refused.entry(tab).or_default();
        *ask_again_at = now.saturating_add(unused_retry_ms(veto, *refusals));
        *refusals = refusals.saturating_add(1);
    }
}
