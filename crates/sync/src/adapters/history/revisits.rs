use std::sync::Arc;

use serde_json::{Value, json};
use state::history::History;
use state::sync_engine::{IndexMap, IndexSet};
use state::{BrowserState, ProfileId};
use sync_protocol::tabs::is_web_url;

use super::{ENGINE_BATCH, HISTORY, HistoryAdapter, data_engine, history_value, record_id};

pub(super) struct Revisits(Vec<(String, i64)>);

impl Revisits {
    pub(super) fn collect(
        history: &History,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        now: i64,
    ) -> Self {
        let mut cuts = Vec::new();
        for key in changed {
            let Some(raw) = visible.get(key) else {
                continue;
            };
            let Some(at) = raw.get("clearedThrough").and_then(Value::as_i64) else {
                continue;
            };
            let url = record_id(HISTORY, key);
            if !is_web_url(url) || at <= 0 || at > now {
                continue;
            }
            let Some(old) = history.get(url).filter(|old| old.url == url) else {
                continue;
            };
            if old.last_visit != at
                && old.earlier_visit != Some(at)
                && !old.visit_times.contains(&at)
            {
                continue;
            }
            if history_value(Some(raw))
                .is_some_and(|v| !v.vt.is_empty() && v.vt.iter().all(|t| *t > at))
            {
                cuts.push((url.to_owned(), at));
            }
        }
        Self(cuts)
    }

    pub(super) fn prune(&self, history: &mut Arc<History>) {
        for (url, through) in &self.0 {
            let history = Arc::make_mut(history);
            let Some(entry) = history.get(url) else {
                continue;
            };
            if entry.last_visit <= *through {
                history.remove(url);
            } else {
                let mut kept = entry.clone();
                kept.visit_times.retain(|t| t > through);
                kept.earlier_visit = kept.earlier_visit.filter(|t| t > through);
                kept.visits = (kept.visit_times.len() as u32).max(1);
                history.upsert(kept);
            }
        }
    }

    pub(super) fn pruned_state(
        &self,
        state: &BrowserState,
        profile: &ProfileId,
    ) -> Option<BrowserState> {
        if self.0.is_empty() {
            return None;
        }
        let mut next = state.clone();
        let engine = state.engine_profile(profile);
        let history = Arc::make_mut(&mut next.history).get_mut(&engine)?;
        self.prune(history);
        Some(next)
    }

    pub(super) fn persist(&self, adapter: &HistoryAdapter, forget: &mut Vec<String>) -> bool {
        for batch in self.0.chunks(ENGINE_BATCH) {
            let reply = data_engine::call(
                &adapter.cx,
                &adapter.profile,
                "ac_history_delete_urls",
                json!({"through":batch}),
            );
            if !reply.is_some_and(|v| v["cleared"] == true) {
                return false;
            }
            forget.extend(batch.iter().map(|(url, _)| url.clone()));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_valid_cutoff_before_every_new_visit_removes_old_visits() {
        let url = "https://a.example/";
        let key = format!("{HISTORY}{url}");
        let mut history = History::default();
        history.record_visit(url, "", None, 100);
        history.record_visit(url, "", None, 300);
        let changed = IndexSet::from([key.clone()]);
        for cutoff in [-1, 0, 99, 100, 199, 200, 400, 501] {
            for visits in [vec![], vec![200], vec![200, 400], vec![400, 200]] {
                let value = json!({"t":"A","n":visits.len(),"vt":visits,"clearedThrough":cutoff});
                let visible = IndexMap::from([(key.clone(), value)]);
                let cuts = Revisits::collect(&history, &visible, &changed, 500);
                let mut after = Arc::new(history.clone());
                cuts.prune(&mut after);
                let expected = if !visits.is_empty() && cutoff == 100 {
                    vec![300]
                } else {
                    vec![100, 300]
                };
                assert_eq!(after.get(url).unwrap().visit_times, expected);
            }
        }
    }
}
