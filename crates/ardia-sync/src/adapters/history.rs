use std::collections::HashSet;
use std::sync::Arc;

use ardia_state::closed::{Removed, forget_removed_pages};
use ardia_state::history::{History, HistoryEntry, MAX_ENTRIES, MAX_VISIT_TIMES};
use ardia_state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use ardia_state::sync_engine::{IndexMap, IndexSet, canonical};
use ardia_state::{BrowserState, ProfileId};
use serde_json::{Value, json};

use super::{CycleContext, HISTORY, InTodaysNames, data_engine, record_id};
pub use ardia_sync_protocol::history::{
    HISTORY_WINDOW_MS as HISTORY_KEPT_MS, MAX_VISIT_TIMES as RECORD_VISIT_TIMES, SAME_VISIT_MS,
};
use ardia_sync_protocol::history::{
    history_since_ms, is_expired_ms, kept_visits_ms as kept_visits, near_ms as near,
    same_visits_ms as same_visits,
};
pub use ardia_sync_protocol::tabs::is_web_page_url;
use ardia_sync_protocol::tabs::is_web_url;

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryValue {
    pub t: String,
    pub n: f64,
    pub vt: Vec<i64>,
}

impl HistoryValue {
    pub fn to_value(&self) -> Value {
        json!({ "t": self.t, "n": ardia_state::json::js_number(self.n), "vt": self.vt })
    }

    fn last_visit(&self) -> i64 {
        self.vt.iter().copied().max().unwrap_or(0).max(0)
    }
}

pub fn history_value(value: Option<&Value>) -> Option<HistoryValue> {
    let v = value?.as_object()?;
    let t = v.get("t")?.as_str()?.to_owned();
    let n = v.get("n")?.as_f64()?;
    let vt = v
        .get("vt")?
        .as_array()?
        .iter()
        .map(|t| t.as_f64().map(|t| t as i64))
        .collect::<Option<Vec<i64>>>()?;
    Some(HistoryValue { t, n, vt })
}

pub fn expired(key: &str, value: &Value, now: i64) -> bool {
    if !key.starts_with(HISTORY) {
        return false;
    }
    history_value(Some(value)).is_some_and(|v| is_expired_ms(v.last_visit(), now))
}

pub fn local_value(entry: &HistoryEntry) -> HistoryValue {
    let vt = if entry.visit_times.is_empty() {
        vec![entry.last_visit]
    } else {
        entry.visit_times.clone()
    };
    HistoryValue {
        t: entry.title.clone(),
        n: f64::from(entry.visits),
        vt,
    }
}

pub fn visit_of(entry: &HistoryEntry, known: Option<HistoryValue>) -> HistoryValue {
    merged_visit(local_value(entry), known)
}

fn merged_visit(local: HistoryValue, known: Option<HistoryValue>) -> HistoryValue {
    match known {
        Some(known)
            if same_visits(&local.vt, &known.vt)
                || local.vt.iter().all(|t| near(&known.vt, *t)) =>
        {
            known
        }
        _ => local,
    }
}

pub struct HistoryAdapter {
    cx: CycleContext,
    profile: ProfileId,
    now: fn() -> i64,
}

struct Settled {
    history: Arc<History>,
    floor: Option<i64>,
    now: i64,
}

pub fn adapter(cx: &CycleContext, profile: &ProfileId) -> Box<dyn Adapter> {
    Box::new(InTodaysNames(HistoryAdapter {
        cx: cx.clone(),
        profile: profile.clone(),
        now: ardia_state::store::now_ms,
    }))
}

fn floor_of(history: &History) -> Option<i64> {
    (history.len() >= MAX_ENTRIES).then(|| history.oldest_visit().unwrap_or(0))
}

pub fn extract_values(
    history: &History,
    now: i64,
    base: &dyn Fn(&str) -> Option<Value>,
) -> (IndexMap<String, Value>, HashSet<String>, Option<i64>) {
    let (values, older) = extract_entries(history.entries(), history.len(), now, |key, entry| {
        visit_of(entry, history_value(base(key).as_ref())).to_value()
    });
    (values, older, floor_of(history))
}

fn extract_entries<'a>(
    entries: impl Iterator<Item = &'a HistoryEntry>,
    count: usize,
    now: i64,
    mut value: impl FnMut(&str, &HistoryEntry) -> Value,
) -> (IndexMap<String, Value>, HashSet<String>) {
    let since = history_since_ms(now);
    let mut values = IndexMap::with_capacity(count);
    let mut older = HashSet::new();
    for entry in entries {
        if !is_web_url(&entry.url) {
            continue;
        }
        let key = format!("{HISTORY}{}", entry.url);
        if entry.last_visit < since {
            older.insert(key);
            continue;
        }
        let visit = value(&key, entry);
        values.insert(key, visit);
    }
    (values, older)
}

const DAY_MS: i64 = 86_400_000;
const ENGINE_BATCH: usize = 128;

impl Adapter for HistoryAdapter {
    fn prefix(&self) -> &str {
        HISTORY
    }

    fn extract_uses_base(&self) -> bool {
        true
    }

    fn extracts_only_from(&self) -> Option<u64> {
        let state = self.cx.view.profile_view(&self.profile)?;
        let day = (self.now)() / DAY_MS;
        state
            .history_of(&self.profile)
            .map(|h| (Arc::as_ptr(h) as u64) ^ (day as u64).rotate_left(48))
    }

    fn edited_at(&self, value: &Value) -> Option<i64> {
        history_value(Some(value)).map(|v| v.last_visit())
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        if !data_engine::history_ready(&self.cx, &self.profile) {
            return None;
        }
        let state = self.cx.view.profile_view(&self.profile)?;
        let history = state.history_of(&self.profile)?.clone();
        let now = (self.now)();
        let since = history_since_ms(now);
        let floor = floor_of(&history);
        let outside = |last| last < since || floor.is_some_and(|f| last <= f);
        let mut ignored = HashSet::new();
        let recent = cx
            .settled::<Settled>()
            .filter(|was| now >= was.now && now / DAY_MS == was.now / DAY_MS && floor >= was.floor)
            .and_then(|was| {
                let delta = history.changed_since(&was.history)?;
                let before = delta
                    .changed
                    .iter()
                    .filter_map(|row| was.history.get(&row.url))
                    .map(|row| row.url.as_str());
                let gone: IndexSet<String> = delta
                    .removed
                    .iter()
                    .copied()
                    .chain(before)
                    .map(|url| format!("{HISTORY}{url}"))
                    .collect();
                Some((delta.changed, gone))
            });
        type Rows<'a> = Box<dyn Iterator<Item = &'a HistoryEntry> + 'a>;
        let (count, rows, only_gone): (_, Rows, _) = match recent {
            Some((rows, gone)) => (rows.len(), Box::new(rows.into_iter()), Some(gone)),
            None => (history.len(), Box::new(history.entries()), None),
        };
        let (values, older) = extract_entries(rows, count, now, |key, entry| {
            let local = local_value(entry);
            let Some(base) = cx.base_json(key) else {
                return local.to_value();
            };
            let value = local.to_value();
            if canonical(&value) == base {
                if outside(local.last_visit()) && cx.state().base.contains_key(key) {
                    ignored.insert(key.to_owned());
                }
                return value;
            }
            let known = history_value(serde_json::from_str(base).ok().as_ref());
            if known.as_ref().is_some_and(|v| outside(v.last_visit()))
                && cx.state().base.contains_key(key)
            {
                ignored.insert(key.to_owned());
            }
            merged_visit(local, known).to_value()
        });
        let known = only_gone
            .clone()
            .map_or_else(|| cx.base_keys(HISTORY), |gone| gone.into_iter().collect());
        for key in known {
            if !values.contains_key(&key)
                && !older.contains(&key)
                && history_value(cx.base(&key).as_ref()).is_some_and(|v| outside(v.last_visit()))
            {
                ignored.insert(key);
            }
        }
        let mut extraction = Extraction::of(values).ignoring(move |key| {
            older.contains(key) || ignored.contains(key) || !is_web_url(record_id(HISTORY, key))
        });
        extraction.only_gone = only_gone;
        extraction.basis = Some(Arc::new(Settled {
            history: history.clone(),
            floor,
            now,
        }));
        Some(extraction)
    }

    fn apply_waits(&self) -> bool {
        !data_engine::profile_open(&self.cx, &self.profile)
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        if !data_engine::history_ready(&self.cx, &self.profile) {
            return false;
        }
        let state = self.cx.host.state();
        let Some(history) = state.history_of(&self.profile).cloned() else {
            return false;
        };
        let Some(plan) = plan_apply(&history, visible, changed, (self.now)()) else {
            return false;
        };
        if plan.updates.is_empty() {
            return true;
        }
        for batch in plan.add.chunks(ENGINE_BATCH) {
            let pages: Vec<Value> = batch
                .iter()
                .map(|(u, t, v)| json!({ "u": u, "t": t, "v": v }))
                .collect();
            let added = data_engine::call(
                &self.cx,
                &self.profile,
                "ac_history_add",
                json!({ "pages": pages, "toleranceMs": SAME_VISIT_MS }),
            );
            if added.is_none() {
                log::warn!("[sync] the engine didn't take synced history visits");
                return false;
            }
        }
        for batch in plan.remove.chunks(ENGINE_BATCH) {
            let removed = data_engine::call(
                &self.cx,
                &self.profile,
                "ac_history_delete_urls",
                json!({ "urls": batch }),
            );
            if removed.is_none() {
                log::warn!("[sync] the engine didn't remove synced history pages");
                return false;
            }
        }
        self.cx
            .host
            .update_state(|state| {
                let syncs = |profile: &ProfileId| {
                    let doc = self.cx.doc.lock();
                    let linked = doc.profiles.get(profile.as_str());
                    linked.is_some_and(|link| link.enabled) && doc.types.get("tabs") == Some(&true)
                };
                (applied_state(state, &self.profile, &plan, &syncs), ())
            })
            .is_some()
    }
}

pub struct ApplyPlan {
    pub add: Vec<(String, String, Vec<i64>)>,
    pub remove: Vec<String>,
    pub updates: IndexMap<String, Option<HistoryEntry>>,
}

pub fn plan_apply(
    history: &History,
    visible: &IndexMap<String, Value>,
    changed: &IndexSet<String>,
    now: i64,
) -> Option<ApplyPlan> {
    let since = history_since_ms(now);
    let mut plan = ApplyPlan {
        add: Vec::new(),
        remove: Vec::new(),
        updates: IndexMap::new(),
    };
    for key in changed {
        let url = record_id(HISTORY, key);
        if !is_web_url(url) {
            continue;
        }
        let value = history_value(visible.get(key));
        if visible.contains_key(key) && value.is_none() {
            return None;
        }
        let old = history.get(url);
        match value {
            Some(v) => {
                let have = old.map(|o| o.visit_times.clone()).unwrap_or_default();
                let fresh: Vec<i64> = kept_visits(&v.vt)
                    .into_iter()
                    .filter(|t| *t >= since && !near(&have, *t))
                    .collect();
                if !fresh.is_empty() {
                    plan.add.push((url.to_owned(), v.t.clone(), fresh.clone()));
                }
                let mut times: Vec<i64> = have.iter().chain(fresh.iter()).copied().collect();
                times.sort_unstable();
                let times = times.split_off(times.len().saturating_sub(MAX_VISIT_TIMES));
                let Some(last) = times.last().copied() else {
                    continue;
                };
                let title = if v.t.is_empty() {
                    old.map(|o| o.title.clone()).unwrap_or_default()
                } else {
                    v.t.clone()
                };
                let visits =
                    (v.n.max(0.0).min(f64::from(u32::MAX)) as u32).max(old.map_or(0, |o| o.visits));
                plan.updates.insert(
                    url.to_owned(),
                    Some(HistoryEntry {
                        url: url.to_owned(),
                        title,
                        favicon: None,
                        visits,
                        last_visit: last,
                        visit_times: times,
                    }),
                );
            }
            None => {
                if old.is_some_and(|o| o.last_visit >= since) {
                    plan.remove.push(url.to_owned());
                    plan.updates.insert(url.to_owned(), None);
                }
            }
        }
    }
    Some(plan)
}

pub fn applied_state(
    state: &BrowserState,
    profile: &ProfileId,
    plan: &ApplyPlan,
    open_tabs_sync: &dyn Fn(&ProfileId) -> bool,
) -> Option<BrowserState> {
    let merged = merged_state(state, profile, &plan.updates);
    let changed = merged.is_some();
    let mut next = merged.unwrap_or_else(|| state.clone());
    let deleted = Removed::Pages(&plan.remove);
    let forgot = forget_removed_pages(&mut next, profile, deleted, open_tabs_sync);
    (changed || forgot).then_some(next)
}

pub fn merged_state(
    state: &BrowserState,
    profile: &ProfileId,
    updates: &IndexMap<String, Option<HistoryEntry>>,
) -> Option<BrowserState> {
    let engine = state.engine_profile(profile);
    let current = state.history.get(&engine).cloned().unwrap_or_default();
    let mut by_url: IndexMap<String, HistoryEntry> = current
        .entries()
        .filter(|entry| !matches!(updates.get(&entry.url), Some(None)))
        .map(|e| (e.url.clone(), e.clone()))
        .collect();
    for (url, update) in updates {
        match update {
            None => continue,
            Some(update) => match by_url.get(url) {
                None => {
                    by_url.insert(url.clone(), update.clone());
                }
                Some(now) => {
                    let mut times: Vec<i64> = now
                        .visit_times
                        .iter()
                        .chain(update.visit_times.iter())
                        .copied()
                        .collect::<std::collections::BTreeSet<_>>()
                        .into_iter()
                        .collect();
                    times = times.split_off(times.len().saturating_sub(MAX_VISIT_TIMES));
                    let merged = HistoryEntry {
                        url: url.clone(),
                        title: if now.title.is_empty() {
                            update.title.clone()
                        } else {
                            now.title.clone()
                        },
                        favicon: now.favicon.clone(),
                        visits: now.visits.max(update.visits),
                        last_visit: times.last().copied().unwrap_or(update.last_visit),
                        visit_times: times,
                    };
                    by_url.insert(url.clone(), merged);
                }
            },
        }
    }
    let mut list: Vec<HistoryEntry> = by_url.into_values().collect();
    list.sort_by_key(|e| std::cmp::Reverse(e.last_visit));
    let next_history = History::from_entries(list);
    if next_history == *current {
        return None;
    }
    let mut next = state.clone();
    Arc::make_mut(&mut next.history).insert(engine, Arc::new(next_history));
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::data_engine::fake;
    use crate::adapters::tests_support::{MemoryTransport, run_cycle};
    use ardia_state::sync_engine::Clock;
    use ardia_state::sync_engine::scope::{
        Listing, ScopeOptions, ScopeState, SyncScopeArgs, Transport, TransportError, sync_scope,
    };

    fn entry(url: &str, title: &str, times: &[i64]) -> HistoryEntry {
        HistoryEntry {
            url: url.into(),
            title: title.into(),
            favicon: None,
            visits: times.len() as u32,
            last_visit: *times.last().unwrap(),
            visit_times: times.to_vec(),
        }
    }

    fn state_with(entries: Vec<HistoryEntry>) -> BrowserState {
        let mut state = BrowserState::default();
        let engine = state.engine_profile(&ProfileId::default_profile());
        Arc::make_mut(&mut state.history).insert(engine, Arc::new(History::from_entries(entries)));
        state
    }

    fn joined() -> ScopeState {
        ScopeState {
            joined: true,
            ..ScopeState::default()
        }
    }

    fn cycle(transport: &MemoryTransport, cx: &CycleContext, scope: &mut ScopeState, device: &str) {
        run_cycle(
            transport,
            "p:x",
            scope,
            device,
            vec![adapter(cx, &ProfileId::default_profile())],
        );
    }

    #[test]
    fn a_page_deleted_elsewhere_leaves_the_closed_tabs_and_one_that_aged_out_stays() {
        let now = ardia_state::store::now_ms();
        let (gone, aged) = ("https://gone.example/", "https://aged.example/");
        let history = [
            entry(gone, "", &[now]),
            entry(aged, "", &[now - HISTORY_KEPT_MS - 1]),
        ];
        let with = |entries: Vec<HistoryEntry>| {
            let mut state = state_with(entries);
            Arc::make_mut(&mut state.closed).tabs = [gone, aged]
                .map(|url| {
                    serde_json::from_value(json!({
                        "id": url, "closedAt": now, "tab": { "url": url, "profileId": "default" }
                    }))
                    .unwrap()
                })
                .to_vec();
            state
        };
        let profile = ProfileId::default_profile();
        let changed: IndexSet<String> = [gone, aged]
            .map(|url| format!("{HISTORY}{url}"))
            .into_iter()
            .collect();
        let known = History::from_entries(history.clone());
        let plan = plan_apply(&known, &IndexMap::new(), &changed, now).unwrap();
        for entries in [history.to_vec(), Vec::new()] {
            let next = applied_state(&with(entries), &profile, &plan, &|_| true).unwrap();
            assert_eq!(next.closed.tabs.len(), 1);
            assert_eq!(next.closed.tabs[0].tab.url, aged);
            assert!(applied_state(&next, &profile, &plan, &|_| true).is_none());
        }
    }

    #[test]
    fn a_shared_deletion_keeps_recently_cleaned_only_for_the_profile_that_syncs() {
        let now = ardia_state::store::now_ms();
        let gone = "https://gone.example/";
        let mut state = BrowserState::default();
        for (id, data) in [("default", None), ("work", Some("default"))] {
            let profile = json!({ "id": id, "name": id, "syncTabs": true, "dataId": data });
            let cleaned = json!({
                "id": id, "closedAt": now, "tab": { "url": gone, "profileId": id }
            });
            Arc::make_mut(&mut state.profiles).insert(
                ProfileId::new(id),
                Arc::new(serde_json::from_value(profile).unwrap()),
            );
            let closed = Arc::make_mut(&mut state.closed);
            closed
                .cleaned_tabs
                .push(serde_json::from_value(cleaned).unwrap());
        }
        let engine = state.engine_profile(&ProfileId::new("work"));
        assert_eq!(engine, state.engine_profile(&ProfileId::default_profile()));
        let visited = History::from_entries([entry(gone, "", &[now])]);
        Arc::make_mut(&mut state.history).insert(engine, Arc::new(visited));
        let (cx, _engine) = fake::context(state, "AAAA");
        for (id, enabled) in [("default", true), ("work", false)] {
            let link = ardia_state::sync::ProfileLink {
                sync_id: id.into(),
                enabled,
                extra: Default::default(),
            };
            cx.doc.lock().profiles.insert(id.into(), link);
        }
        let mut history = HistoryAdapter {
            cx,
            profile: ProfileId::default_profile(),
            now: ardia_state::store::now_ms,
        };
        let changed = [format!("{HISTORY}{gone}")].into_iter().collect();
        let scope = ScopeState::default();
        let records = ApplyRecords::new(&scope, now, 0, false, &|| false);
        assert!(history.apply(&IndexMap::new(), &changed, &records));
        let left = history.cx.host.state().closed.cleaned_tabs.clone();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].tab.profile_id, ProfileId::default_profile());
    }

    #[test]
    fn history_writes_bound_both_engine_calls_without_dropping_the_tail() {
        let now = ardia_state::store::now_ms();
        let (cx, engine) = fake::context(state_with(vec![]), "AAAA");
        let mut history = HistoryAdapter {
            cx,
            profile: ProfileId::default_profile(),
            now: ardia_state::store::now_ms,
        };
        let visible: IndexMap<_, _> = (0..257)
            .map(|i| {
                (
                    format!("h:https://example.org/{i}"),
                    json!({"t":"Page","n":1,"vt":[now]}),
                )
            })
            .collect();
        let changed = visible.keys().cloned().collect();
        let scope = ScopeState::default();
        let records = ApplyRecords::new(&scope, now, 0, false, &|| false);
        assert!(history.apply(&visible, &changed, &records));
        assert!(history.apply(&IndexMap::new(), &changed, &records));
        for (service, key) in [
            ("ac_history_add", "pages"),
            ("ac_history_delete_urls", "urls"),
        ] {
            let sizes: Vec<_> = engine
                .calls
                .lock()
                .iter()
                .filter(|(name, _)| name == service)
                .map(|(_, args)| args[key].as_array().unwrap().len())
                .collect();
            assert_eq!(sizes, [128, 128, 1]);
        }
    }

    #[test]
    fn values_match_the_old_shape_and_keep_known_records() {
        let now = ardia_state::store::now_ms();
        let h = History::from_entries(vec![
            entry("https://a.com/", "A", &[now - 10, now - 5]),
            entry("ardia://settings", "S", &[now]),
            entry("file:///Users/ann/Taxes.pdf", "T", &[now]),
            entry("https://old.com/", "O", &[now - HISTORY_KEPT_MS - 5]),
        ]);
        let (values, older, _) = extract_values(&h, now, &|_| None);
        assert_eq!(
            values.get("h:https://a.com/"),
            Some(&json!({ "t": "A", "n": 2, "vt": [now - 10, now - 5] }))
        );
        assert_eq!(values.len(), 1);
        assert!(older.contains("h:https://old.com/"));
        let known = json!({ "t": "A", "n": 9, "vt": [now - 20, now - 10, now - 5] });
        let (values, _, _) = extract_values(&h, now, &|_| Some(known.clone()));
        assert_eq!(values["h:https://a.com/"], known);
        assert!(expired("h:x", &json!({ "t": "", "n": 1, "vt": [1] }), now));
        assert!(!expired(
            "bm:x",
            &json!({ "t": "", "n": 1, "vt": [1] }),
            now
        ));
    }

    #[test]
    fn two_macs_end_with_the_union_of_their_visits() {
        let now = ardia_state::store::now_ms();
        let transport = MemoryTransport::default();
        let (a, engine_a) = fake::context(
            state_with(vec![entry("https://a.com/", "A", &[now - 100])]),
            "AAAA",
        );
        let (b, _) = fake::context(
            state_with(vec![
                entry("https://a.com/", "A", &[now - 50]),
                entry("https://b.com/", "B", &[now - 40]),
            ]),
            "BBBB",
        );
        let profile = ProfileId::default_profile();
        let mut sa = joined();
        let mut sb = joined();
        cycle(&transport, &a, &mut sa, "AAAA");
        cycle(&transport, &b, &mut sb, "BBBB");
        cycle(&transport, &a, &mut sa, "AAAA");
        let state = a.host.state();
        let ha = state.history_of(&profile).unwrap();
        assert_eq!(
            ha.get("https://a.com/").unwrap().visit_times,
            vec![now - 100, now - 50]
        );
        assert!(ha.get("https://b.com/").is_some());
        assert!(engine_a.names().contains(&"ac_history_add".to_owned()));
        cycle(&transport, &a, &mut sa, "AAAA");
        cycle(&transport, &b, &mut sb, "BBBB");
        assert_eq!(
            sa.records["h:https://a.com/"],
            sb.records["h:https://a.com/"]
        );
        let hb = b.host.state();
        assert_eq!(
            hb.history_of(&profile)
                .unwrap()
                .get("https://a.com/")
                .unwrap()
                .visit_times,
            vec![now - 100, now - 50]
        );
    }

    #[test]
    fn a_local_file_visit_never_leaves_arrives_or_deletes() {
        let now = ardia_state::store::now_ms();
        let transport = MemoryTransport::default();
        let (ours, theirs) = ("file:///Users/ann/Taxes.pdf", "file:///Users/bo/Notes.txt");
        let visit = json!({ "t": "", "n": 1, "vt": [now - 50] });
        let key = |url: &str| format!("{HISTORY}{url}");
        transport.inject("p:x", "CCCC", vec![(&key(theirs), visit)]);
        transport.inject("p:x", "CCCC", vec![(&key(ours), Value::Null)]);
        let history = vec![
            entry(ours, "", &[now - 50]),
            entry("https://a.com/", "A", &[now - 40]),
        ];
        let (a, _) = fake::context(state_with(history), "AAAA");
        let mut sa = joined();
        cycle(&transport, &a, &mut sa, "AAAA");
        cycle(&transport, &a, &mut sa, "AAAA");
        let state = a.host.state();
        let kept = state.history_of(&ProfileId::default_profile()).unwrap();
        assert!(kept.get(ours).is_some(), "a deletion elsewhere leaves it");
        assert!(
            kept.get(theirs).is_none(),
            "another device's path isn't added"
        );
        let sent: Vec<String> = transport
            .all_ops()
            .into_iter()
            .filter(|(k, v)| !v.is_null() && !k.contains("/bo/"))
            .map(|(k, _)| k)
            .collect();
        assert_eq!(sent, [key("https://a.com/")]);
    }

    #[test]
    fn a_failed_engine_write_keeps_the_history_change_pending() {
        let now = ardia_state::store::now_ms();
        let transport = MemoryTransport::default();
        let (a, engine_a) = fake::context(
            state_with(vec![entry("https://a.com/", "A", &[now - 100])]),
            "AAAA",
        );
        let (b, _) = fake::context(
            state_with(vec![entry("https://b.com/", "B", &[now - 40])]),
            "BBBB",
        );
        let profile = ProfileId::default_profile();
        let mut sa = joined();
        let mut sb = joined();
        cycle(&transport, &a, &mut sa, "AAAA");
        cycle(&transport, &b, &mut sb, "BBBB");
        engine_a.failing.lock().push("ac_history_add".into());
        cycle(&transport, &a, &mut sa, "AAAA");
        assert!(
            a.host
                .state()
                .history_of(&profile)
                .unwrap()
                .get("https://b.com/")
                .is_none(),
            "history the engine refused isn't shown as synced"
        );
        assert!(
            sa.base.get("h:https://b.com/").is_none(),
            "a refused write doesn't advance the base"
        );
        engine_a.failing.lock().clear();
        cycle(&transport, &a, &mut sa, "AAAA");
        assert!(
            a.host
                .state()
                .history_of(&profile)
                .unwrap()
                .get("https://b.com/")
                .is_some()
        );
        assert!(sa.base.get("h:https://b.com/").is_some());
    }

    #[test]
    fn history_for_a_profile_the_engine_hasnt_opened_waits_untried_and_lands_once_it_opens() {
        let now = ardia_state::store::now_ms();
        let transport = MemoryTransport::default();
        let (a, engine_a) = fake::context(
            state_with(vec![entry("https://a.com/", "A", &[now - 100])]),
            "AAAA",
        );
        let (b, _) = fake::context(
            state_with(vec![entry("https://b.com/", "B", &[now - 40])]),
            "BBBB",
        );
        let profile = ProfileId::default_profile();
        let mut sa = joined();
        let mut sb = joined();
        cycle(&transport, &a, &mut sa, "AAAA");
        cycle(&transport, &b, &mut sb, "BBBB");
        engine_a.closed.lock().push(profile.clone());
        engine_a.calls.lock().clear();
        for _ in 0..3 {
            cycle(&transport, &a, &mut sa, "AAAA");
        }
        assert!(
            !engine_a.names().iter().any(|name| name == "ac_history_add"),
            "nothing is written into a profile the engine hasn't opened"
        );
        assert!(sa.unapplied.iter().any(|key| key == "h:https://b.com/"));
        assert!(sa.base.get("h:https://b.com/").is_none());
        engine_a.closed.lock().clear();
        cycle(&transport, &a, &mut sa, "AAAA");
        assert!(
            a.host
                .state()
                .history_of(&profile)
                .unwrap()
                .get("https://b.com/")
                .is_some(),
            "the waiting visit lands once the profile opens"
        );
        assert!(sa.base.get("h:https://b.com/").is_some());
    }

    #[test]
    fn unloaded_history_publishes_and_deletes_nothing() {
        let (cx, _) = fake::context(BrowserState::default(), "AAAA");
        let profile = ProfileId::default_profile();
        let mut state = ScopeState::default();
        state.put_base(
            "h:https://a.com/",
            "{\"n\":1,\"t\":\"A\",\"vt\":[5]}".into(),
        );
        let mut adapter = adapter(&cx, &profile);
        let ecx = ExtractContext::new(&state, 0);
        assert!(adapter.extract(&ecx).is_none());
    }

    thread_local! {
        static CLOCK: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    }

    struct Watched(HistoryAdapter, std::rc::Rc<std::cell::RefCell<Vec<bool>>>);

    impl Adapter for Watched {
        fn prefix(&self) -> &str {
            self.0.prefix()
        }
        fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
            let found = self.0.extract(cx);
            let quick = found.as_ref().map(|found| found.only_gone.is_some());
            assert!(quick != Some(true) || cx.state().applying.is_none());
            self.1.borrow_mut().extend(quick);
            found
        }
        fn apply(
            &mut self,
            visible: &IndexMap<String, Value>,
            changed: &IndexSet<String>,
            records: &ApplyRecords,
        ) -> bool {
            self.0.apply(visible, changed, records)
        }
        fn apply_waits(&self) -> bool {
            self.0.apply_waits()
        }
        fn edited_at(&self, value: &Value) -> Option<i64> {
            self.0.edited_at(value)
        }
        fn extracts_only_from(&self) -> Option<u64> {
            self.0.extracts_only_from()
        }
        fn extract_uses_base(&self) -> bool {
            self.0.extract_uses_base()
        }
    }

    struct Refusing<'a>(&'a MemoryTransport, bool);

    impl Transport for Refusing<'_> {
        fn write(&self, scope: &str, payload: &str) -> Result<String, TransportError> {
            if self.1 {
                return Err(TransportError::Failed("full".into()));
            }
            self.0.write(scope, payload)
        }
        fn read(&self, scope: &str, known: &[String]) -> Result<Listing, TransportError> {
            self.0.read(scope, known)
        }
        fn remove(&self, scope: &str, ids: &[String]) -> Result<(), TransportError> {
            self.0.remove(scope, ids)
        }
    }

    struct Device {
        cx: CycleContext,
        engine: Arc<fake::FakeEngine>,
        folder: MemoryTransport,
        scope: ScopeState,
        clock: Clock,
        quick: std::rc::Rc<std::cell::RefCell<Vec<bool>>>,
    }

    impl Device {
        fn new(entries: Vec<HistoryEntry>) -> Device {
            let (cx, engine) = fake::context(state_with(entries), "AAAA");
            Device {
                cx,
                engine,
                folder: MemoryTransport::default(),
                scope: ScopeState::default(),
                clock: Clock::with_now("AAAA", None, || CLOCK.get()),
                quick: Default::default(),
            }
        }

        fn edit(&self, edit: impl Fn(&mut History)) {
            self.cx.host.update_state(|state| {
                let mut next = state.clone();
                let engine = state.engine_profile(&ProfileId::default_profile());
                edit(Arc::make_mut(
                    Arc::make_mut(&mut next.history).entry(engine).or_default(),
                ));
                (Some(next), ())
            });
        }

        fn pass(&mut self, refuse: bool, cancel: bool) -> bool {
            let adapter = HistoryAdapter {
                cx: self.cx.clone(),
                profile: ProfileId::default_profile(),
                now: || CLOCK.get(),
            };
            sync_scope(SyncScopeArgs {
                scope: "p:x",
                state: &mut self.scope,
                transport: &Refusing(&self.folder, refuse),
                adapters: &mut [Box::new(Watched(adapter, self.quick.clone()))],
                clock: &mut self.clock,
                device: "AAAA",
                now: &|| CLOCK.get(),
                options: ScopeOptions {
                    expired: Some(&expired),
                    hold_apply: Some(&|| cancel),
                    persist_applying: Some(Box::new(|_| Ok(()))),
                    native_save_ms: 0.0,
                    compact_after_files: 12,
                    ..ScopeOptions::default()
                },
            })
            .is_ok()
        }

        fn full_pass(&mut self, refuse: bool, cancel: bool) -> bool {
            self.scope = self.scope.clone();
            self.pass(refuse, cancel)
        }
    }

    fn assert_same(quick: &Device, full: &Device, at: &str) {
        assert!(quick.scope == full.scope, "{at}");
        let saved = |device: &Device| {
            let mut saved = device.scope.to_value();
            for applying in saved["applying"].as_array_mut().into_iter().flatten() {
                applying.as_object_mut().unwrap().remove("done");
            }
            saved
        };
        assert_eq!(saved(quick), saved(full), "{at}");
        assert_eq!(quick.folder.all_ops(), full.folder.all_ops(), "{at}");
        let history = |device: &Device| {
            let state = device.cx.host.state();
            state.history_of(&ProfileId::default_profile()).cloned()
        };
        assert!(history(quick) == history(full), "{at}");
    }

    #[test]
    fn a_quick_pass_finds_the_same_changes_as_a_full_pass() {
        let (mut quick_passes, mut passes) = (0, 0);
        for seed in 1..=60u64 {
            let mut random = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut below = |n: u64| {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                random % n
            };
            CLOCK.set(1_795_656_501_578);
            let mut devices = [Device::new(vec![]), Device::new(vec![])];
            let mut there = (String::new(), 0);
            for step in 0..250 {
                let now = CLOCK.get() + 1 + below(5_000) as i64;
                CLOCK.set(now);
                let page = below(40);
                let url = match page {
                    0 => "file:///Users/ann/Taxes.pdf".to_owned(),
                    1..=6 => format!("https://p{}.test", page / 2),
                    7..=12 => format!("https://p{}.test/", (page - 6) / 2),
                    _ => format!("https://p{page}.test/"),
                };
                let roll = below(40);
                if matches!(roll, 28..=30) {
                    there = (url.clone(), now - 9_000);
                }
                let (cut, back) = (below(3) as i64, below(90 * 86_400_000) as i64);
                for device in &mut devices {
                    match roll {
                        0..=16 => device.edit(|h| h.record_visit(&url, "Page", None, now - cut)),
                        17 | 18 => device.edit(|h| {
                            h.record_visit(&url, "Old", None, now - HISTORY_KEPT_MS + cut * 2_000);
                        }),
                        19 | 20 => device.edit(|h| {
                            h.update_visit_metadata(&url, &format!("T{step}"), None);
                        }),
                        21 => device.edit(|h| {
                            h.update_visit_metadata(&url, "", Some(&step.to_string()));
                        }),
                        22..=24 => device.edit(|h| {
                            h.remove(&url);
                        }),
                        25 => device.edit(|h| {
                            h.remove(&url);
                            h.record_visit(&url, "Again", None, now);
                        }),
                        26 => device.edit(|h| {
                            h.remove_between(now - back, i64::MAX);
                        }),
                        27 => device.edit(History::clear),
                        28..=30 => {
                            let value = json!({ "t": "There", "n": 3, "vt": [now - 9_000] });
                            let value = if cut == 0 { Value::Null } else { value };
                            let key = format!("{HISTORY}{url}");
                            device
                                .folder
                                .inject_at("p:x", "BBBB", now, vec![(&key, value)]);
                        }
                        31 => CLOCK.set(now + 86_400_000 * [1, 30, 91][cut as usize]),
                        32 => {
                            CLOCK.set(now - 60_000);
                            device.edit(|h| h.record_visit(&url, "Back", None, now - 60_000));
                        }
                        33 => device.scope = ScopeState::default(),
                        34 => {
                            let mut failing = device.engine.failing.lock();
                            if failing.is_empty() {
                                failing.push("ac_history_add".into());
                            } else {
                                failing.clear();
                            }
                        }
                        35 | 36 if there.1 > 0 => device.edit(|h| {
                            let same = entry(&there.0, "There", &[there.1]);
                            h.upsert(HistoryEntry { visits: 3, ..same });
                        }),
                        _ => {}
                    }
                }
                let [quick, full] = &mut devices;
                if below(3) > 0 {
                    let (refuse, cancel) = (below(9) == 0, below(9) == 0);
                    let ran = quick.pass(refuse, cancel);
                    assert_eq!(ran, full.full_pass(refuse, cancel));
                    assert_same(quick, full, &format!("seed {seed} step {step}"));
                }
            }
            let ran = devices[0].quick.borrow();
            quick_passes += ran.iter().filter(|quick| **quick).count();
            passes += ran.len();
        }
        assert!(quick_passes * 4 > passes, "{quick_passes} of {passes}");
        assert!(quick_passes < passes);
    }

    #[test]
    fn a_page_replaced_by_one_with_a_root_slash_leaves_the_other_devices() {
        CLOCK.set(1_795_656_501_578);
        let mut devices = [Device::new(vec![]), Device::new(vec![])];
        for device in &mut devices {
            device.edit(|h| h.record_visit("https://a.test?x", "", None, CLOCK.get()));
        }
        for step in 0..3 {
            let [quick, full] = &mut devices;
            assert!(quick.pass(false, false) && full.full_pass(false, false));
            assert_same(quick, full, &format!("step {step}"));
            CLOCK.set(CLOCK.get() + 1_000);
            if step == 1 {
                for device in &devices {
                    device.edit(|h| {
                        h.clear();
                        h.record_visit("https://a.test/?x", "", None, CLOCK.get());
                    });
                }
            }
        }
        let base = &devices[0].scope.base;
        assert!(!base.contains_key(&format!("{HISTORY}https://a.test?x")));
        assert!(base.contains_key(&format!("{HISTORY}https://a.test/?x")));
    }

    #[test]
    fn pages_visited_between_two_passes_always_sync() {
        CLOCK.set(1_795_656_501_578);
        for others in [false, true] {
            let mut device = Device::new(vec![]);
            assert!(device.pass(false, false) && device.pass(false, false));
            for step in 0..200 {
                if others {
                    let key = format!("{HISTORY}https://there{step}.test/");
                    let value = json!({ "t": "", "n": 1, "vt": [CLOCK.get()] });
                    device
                        .folder
                        .inject_at("p:x", "BBBB", CLOCK.get(), vec![(&key, value)]);
                    device.engine.failing.lock().push("ac_history_add".into());
                    device.pass(false, false);
                    assert!(device.scope.unapplied.contains(&key), "{key}");
                }
                let urls = [0, 1].map(|n| format!("https://p{step}.test/{n}"));
                for url in &urls {
                    device.edit(|h| h.record_visit(url, "", None, CLOCK.get()));
                }
                assert!(device.pass(false, false));
                for url in urls {
                    let key = format!("{HISTORY}{url}");
                    assert!(device.scope.base.contains_key(&key), "{key}");
                }
            }
        }
    }

    #[test]
    fn a_pass_after_a_failed_or_cancelled_one_reads_everything() {
        CLOCK.set(1_795_656_501_578);
        let mut device = Device::new(vec![]);
        let mut visit_and_pass = |refuse, cancel| {
            CLOCK.set(CLOCK.get() + 1_000);
            let at = CLOCK.get();
            device.edit(|h| h.record_visit(&format!("https://p{at}.test/"), "", None, at));
            if cancel {
                let key = format!("{HISTORY}https://there{at}.test/");
                let value = json!({ "t": "", "n": 1, "vt": [at] });
                device
                    .folder
                    .inject_at("p:x", "BBBB", at, vec![(&key, value)]);
            }
            device.quick.borrow_mut().clear();
            assert_eq!(device.pass(refuse, cancel), !refuse);
            assert_eq!(device.scope.unapplied.is_empty(), !cancel);
            device.quick.borrow().first().copied()
        };
        for (refuse, cancel) in [(true, false), (false, true)] {
            for quick in [false, false, true] {
                let first = visit_and_pass(false, false);
                assert!(!quick || first == Some(true));
            }
            assert_eq!(visit_and_pass(refuse, cancel), Some(true));
            assert_eq!(visit_and_pass(false, false), Some(false));
        }
    }

    #[test]
    fn a_full_history_that_drops_its_oldest_page_syncs_the_same_quickly() {
        CLOCK.set(1_795_656_501_578);
        let now = CLOCK.get();
        let rows: Vec<HistoryEntry> = (0..MAX_ENTRIES)
            .map(|i| {
                entry(
                    &format!("https://p{i}.test/"),
                    "",
                    &[now - 1_000_000 + i as i64],
                )
            })
            .collect();
        let mut devices = [Device::new(rows.clone()), Device::new(rows)];
        for step in 0..9 {
            let now = now + step;
            CLOCK.set(now);
            for device in &mut devices {
                device.edit(|h| match step {
                    0 | 1 => {}
                    5 => assert!(h.remove("https://p500.test/")),
                    8 => {
                        assert!(h.remove("https://p600.test/"));
                        h.record_visit("https://older.test/", "", None, now - 2_000_000);
                    }
                    _ => h.record_visit(&format!("https://new{step}.test/"), "", None, now),
                });
            }
            devices[0].quick.borrow_mut().clear();
            assert!(devices[0].pass(false, false));
            assert!(devices[1].full_pass(false, false));
            assert_same(&devices[0], &devices[1], &format!("step {step}"));
            let quick = devices[0].quick.borrow().first().copied();
            assert_eq!(quick, Some(matches!(step, 2..=4 | 6 | 7)), "step {step}");
        }
    }

    #[test]
    #[ignore = "@serviroo until 2027-06-30: opt-in timing, cargo test --release -p ardia-sync one_visit_pass_timing -- --ignored --nocapture --test-threads=1"]
    fn one_visit_pass_timing() {
        for rows in [1_000, 10_000, 100_000] {
            CLOCK.set(ardia_state::store::now_ms());
            let now = CLOCK.get();
            let entries = (0..rows)
                .map(|i| {
                    let times: Vec<i64> =
                        (0..3).map(|n| now - 9_000_000 + i * 50 + n * 9).collect();
                    entry(
                        &format!("https://site{}.test/page/{i}", i % 700),
                        "A page",
                        &times,
                    )
                })
                .collect();
            let mut device = Device::new(entries);
            assert!(device.pass(false, false) && device.pass(false, false));
            let mut took = Vec::new();
            for visit in 0..9 {
                CLOCK.set(now + visit);
                let url = format!("https://new{visit}.test/");
                device.edit(|h| h.record_visit(&url, "New", None, now + visit));
                let start = std::time::Instant::now();
                assert!(device.pass(false, false));
                took.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            took.sort_by(f64::total_cmp);
            println!(
                "{rows} rows: median {:.3} ms, {:.3} to {:.3} ms",
                took[4], took[0], took[8]
            );
        }
    }
}
