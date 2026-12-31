use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use state::actions::Action;
use state::history::page_key;
use state::sync::SyncDoc;
use state::sync_engine::scope::Extraction;
use state::{BrowserState, ProfileId};
use sync_protocol::history::history_since_ms;

use super::{CycleContext, HistoryValue};
use crate::SyncEngine;

pub(crate) const REMOVALS: &str = "historyRemovals";

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRemoval {
    profile: ProfileId,
    pages: Vec<(String, i64)>,
    since: Option<i64>,
    until: i64,
}

fn digest(url: &str) -> String {
    let (document, route) = page_key(url);
    let hash = Sha256::new()
        .chain_update(document)
        .chain_update([0])
        .chain_update(route);
    format!("{:x}", hash.finalize())
}

impl HistoryRemoval {
    pub fn from_action(
        action: &Action,
        state: impl FnOnce() -> Arc<BrowserState>,
        now: impl FnOnce() -> i64,
    ) -> Option<Self> {
        let (profile, urls, since, until) = match action {
            Action::RemoveHistory { profile, url } => {
                (profile, std::slice::from_ref(url), None, now())
            }
            Action::RemoveHistoryPages { profile, urls } if !urls.is_empty() => {
                (profile, urls.as_slice(), None, now())
            }
            Action::ClearHistory {
                profile,
                since,
                until,
            } => (profile, &[][..], *since, *until),
            _ => return None,
        };
        if profile.is_incognito() {
            return None;
        }
        let state = state();
        let history = state.history_of(profile);
        let pages = urls
            .iter()
            .map(|url| {
                let last = history.and_then(|h| h.get(url)).map(|e| e.last_visit);
                (digest(url), last.map_or(until, |last| last.max(until)))
            })
            .collect();
        let owner = state
            .profiles
            .get(profile)
            .and_then(|profile| profile.data_id.as_deref())
            .map_or_else(|| profile.clone(), ProfileId::new);
        Some(Self {
            profile: owner,
            pages,
            since,
            until,
        })
    }

    pub(crate) fn record_in(self, doc: &mut SyncDoc) -> bool {
        let Some(scope) = scope(doc, &self.profile) else {
            return false;
        };
        let all = doc
            .extra
            .entry(REMOVALS)
            .or_insert_with(|| Value::Object(Default::default()));
        let Some(all) = all.as_object_mut() else {
            return false;
        };
        let mut pending: Removals = all
            .get(&scope)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let oldest = history_since_ms(self.until);
        pending.pages.retain(|_, at| *at >= oldest);
        pending.ranges.retain(|(_, end)| *end >= oldest);
        if self.pages.is_empty() {
            if self.since.is_none() {
                pending.pages.retain(|_, at| *at > self.until);
                pending.ranges.retain(|(_, end)| *end > self.until);
            }
            pending.ranges.push((self.since.unwrap_or(0), self.until));
        }
        for (page, until) in self.pages {
            let known = pending.pages.entry(page).or_insert(until);
            *known = (*known).max(until);
        }
        all.insert(scope, serde_json::json!(pending));
        true
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Removals {
    pages: BTreeMap<String, i64>,
    ranges: Vec<(i64, i64)>,
    #[serde(skip)]
    targets: HashSet<String>,
}

fn scope(doc: &SyncDoc, profile: &ProfileId) -> Option<String> {
    let link = doc.profiles.get(profile.as_str())?;
    Some(crate::profile_scope(&link.sync_id))
}

impl SyncEngine {
    pub fn record_history_removal(self: &Arc<Self>, removal: HistoryRemoval) {
        if !removal.record_in(&mut self.doc.lock()) {
            return;
        }
        self.queue_setting_edit(|_| {}, |engine, _| engine.save_doc_now().is_ok(), None);
        self.note_store_edit();
    }
}

impl Removals {
    pub(super) fn read(cycle: &CycleContext, profile: &ProfileId) -> Option<(String, Self)> {
        let doc = cycle.doc.lock();
        let scope = scope(&doc, profile)?;
        let saved = doc.extra.get(REMOVALS)?.get(&scope)?;
        Some((scope, serde_json::from_value(saved.clone()).ok()?))
    }

    pub(super) fn remove(&mut self, key: &str, value: &mut HistoryValue) {
        let page = (!self.pages.is_empty()).then(|| digest(super::record_id(super::HISTORY, key)));
        let until = page.as_ref().and_then(|id| self.pages.get(id));
        let before = value.vt.len();
        value.vt.retain(|at| {
            until.is_none_or(|end| at > end)
                && !self
                    .ranges
                    .iter()
                    .any(|(start, end)| start <= at && at <= end)
        });
        if before != value.vt.len() {
            self.targets.insert(key.to_owned());
            value.n = f64::from(u32::try_from(value.vt.len()).unwrap_or(u32::MAX));
        }
    }

    pub(super) fn settle(
        self,
        cycle: &CycleContext,
        scope: String,
        extraction: Extraction,
        joined: bool,
    ) -> Extraction {
        let doc = cycle.doc.clone();
        let saved = serde_json::json!(self);
        if joined && self.targets.is_empty() {
            retire(&mut doc.lock(), &scope, &saved);
            return extraction;
        }
        extraction.on_published(move |keys| {
            if self.targets.is_subset(keys) {
                retire(&mut doc.lock(), &scope, &saved);
            }
        })
    }
}

fn retire(doc: &mut SyncDoc, scope: &str, saved: &Value) {
    if let Some(all) = doc.extra.get_mut(REMOVALS).and_then(Value::as_object_mut)
        && all.get(scope) == Some(saved)
    {
        all.remove(scope);
        if all.is_empty() {
            doc.extra.shift_remove(REMOVALS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use state::history::{History, HistoryEntry};
    use state::sync::ProfileLink;

    #[test]
    fn deleting_a_page_covers_its_visits_ahead_of_this_clock() {
        let (url, now) = ("https://ahead.example/", 1_750_000_000_000);
        let ahead = now + 3_600_000;
        let profile = ProfileId::default_profile();
        let mut state = BrowserState::default();
        let engine = state.engine_profile(&profile);
        let entry = HistoryEntry {
            url: url.into(),
            title: String::new(),
            favicon: None,
            visits: 2,
            last_visit: ahead,
            visit_times: vec![now - 1, ahead],
            earlier_visit: None,
        };
        let history = History::from_entries(vec![entry]);
        Arc::make_mut(&mut state.history).insert(engine, Arc::new(history));
        let state = Arc::new(state);
        let mut doc = SyncDoc::default();
        let link = ProfileLink {
            sync_id: "default".into(),
            enabled: true,
            extra: Default::default(),
        };
        doc.profiles.insert("default".into(), link);
        let action = Action::RemoveHistoryPages {
            profile,
            urls: vec![url.into()],
        };
        let removal = HistoryRemoval::from_action(&action, || state.clone(), || now).unwrap();
        assert!(removal.record_in(&mut doc));
        let gone = || Arc::new(BrowserState::default());
        let again = HistoryRemoval::from_action(&action, gone, || now + 1).unwrap();
        assert!(again.record_in(&mut doc));
        let saved = doc.extra.get(REMOVALS).unwrap()[crate::profile_scope("default")].clone();
        let mut pending: Removals = serde_json::from_value(saved).unwrap();
        let mut value = HistoryValue {
            t: String::new(),
            n: 3.0,
            vt: vec![now - 1, ahead, ahead + 1],
        };
        pending.remove(&format!("{}{url}", super::super::HISTORY), &mut value);
        assert_eq!(value.vt, [ahead + 1]);
    }
}
