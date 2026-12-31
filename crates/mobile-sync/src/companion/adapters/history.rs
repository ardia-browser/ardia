use super::{
    HISTORY_WINDOW_MS, LocalVisit, MAX_VISIT_TIMES, Shared, float, is_web_url, last_visit_of,
};
use crate::companion::state::{Num, Stamps};
use crate::js;
use serde_json::{Value, json};
use std::collections::HashSet;
use sync_merge::scope::ApplyRecords;
use sync_merge::{
    Adapter, ExtractContext, Extraction, IndexMap, IndexSet, Millis, ScopeState, hlc_wall,
};

use sync_protocol::history::{
    CLEARED_RANGE_PREFIX, cleared_range_ms, is_cleared_ms, near_f64 as near,
    union_times_f64 as union_times,
};

fn kept_times(values: &[Value]) -> Vec<f64> {
    if values.len() > MAX_VISIT_TIMES {
        let finite: Vec<f64> = values.iter().filter_map(js::finite).collect();
        union_times(&finite, &[])
    } else {
        values.iter().map(js::to_number).collect()
    }
}

fn oldest_kept(times: &[f64]) -> f64 {
    if times.len() >= MAX_VISIT_TIMES {
        times.iter().fold(f64::INFINITY, |m, t| js::min(m, *t))
    } else {
        f64::NEG_INFINITY
    }
}

fn times_value(times: &[f64]) -> Value {
    Value::Array(times.iter().map(|t| js::number(*t)).collect())
}

fn floor_of(floors: &Stamps, url: &str) -> f64 {
    floors.get(url).map_or(f64::NEG_INFINITY, |n| n.0)
}

fn known_visits(known: &Value) -> Vec<f64> {
    let list: Vec<Value> = js::field(known, "vt")
        .and_then(Value::as_array)
        .map_or_default(|l| {
            l.iter()
                .filter(|t| js::finite(t).is_some())
                .cloned()
                .collect()
        });
    kept_times(&list)
}

fn cleared_ranges(state: &ScopeState, now: Millis) -> Vec<(i64, i64)> {
    let shared = state.records_with(CLEARED_RANGE_PREFIX).into_iter();
    shared
        .filter_map(|(_, record)| {
            let end = |name: &str| record.v.get(name)?.as_i64();
            cleared_range_ms(end("from")?, end("to")?, now)
        })
        .collect()
}

pub struct ProfileVisit {
    pub visit: LocalVisit,
    pub profile: String,
}

pub struct HistoryAdapter {
    pub scope: String,
    pub visits: Vec<ProfileVisit>,
    pub profiles: Vec<String>,
    pub work: Shared,
    pub has_visits: bool,
    pub pulled: bool,
    pub extracts: u32,
}

struct UrlEntry {
    title: String,
    times: Vec<f64>,
    profiles: IndexSet<String>,
    newest: f64,
}

impl HistoryAdapter {
    fn ready(&mut self) -> bool {
        if !self.has_visits {
            return false;
        }
        if self.pulled {
            return true;
        }
        self.extracts += 1;
        self.extracts > 1
    }
}

impl Adapter for HistoryAdapter {
    fn prefix(&self) -> &'static str {
        "h:"
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        if !self.ready() {
            return None;
        }
        let now = float(cx.now);
        let since = now - float(HISTORY_WINDOW_MS);
        let mut by_url: IndexMap<String, UrlEntry> = IndexMap::new();
        for ProfileVisit { visit, profile } in &self.visits {
            if !is_web_url(&visit.u) {
                continue;
            }
            let times: Vec<f64> = visit
                .vt
                .iter()
                .copied()
                .filter(|t| t.is_finite() && *t >= since)
                .collect();
            if times.is_empty() {
                continue;
            }
            let entry = by_url.entry(visit.u.clone()).or_insert_with(|| UrlEntry {
                title: String::new(),
                times: Vec::new(),
                profiles: IndexSet::new(),
                newest: 0.0,
            });
            entry.times.extend_from_slice(&times);
            entry.profiles.insert(profile.clone());
            let newest = times.iter().fold(f64::NEG_INFINITY, |m, t| m.max(*t));
            if newest >= entry.newest {
                entry.newest = newest;
                if !visit.t.is_empty() {
                    entry.title.clone_from(&visit.t);
                }
            }
        }
        let cleared = cleared_ranges(cx.state(), cx.now);
        let mut work = self.work.lock();
        let mut values = IndexMap::new();
        for (url, entry) in by_url {
            let key = format!("h:{url}");
            let known = cx.remote(&key);
            let floors = work.floors.entry(self.scope.clone()).or_default();
            if known.is_some_and(Value::is_null) {
                let deleted_at = cx.stamp(&key).map_or(0.0, |h| float(hlc_wall(h))).min(now);
                if deleted_at > floor_of(floors, &url) {
                    floors.insert(url.clone(), Num(deleted_at));
                }
            }
            let floor = floor_of(floors, &url);
            let mut fresh: Vec<f64> = entry.times.iter().copied().filter(|t| *t > floor).collect();
            let kept_here = !fresh.is_empty();
            fresh.retain(|t| !is_cleared_ms(&cleared, js::millis_of(*t)));
            let local = union_times(&[], &fresh);
            if local.is_empty() && kept_here {
                continue;
            }
            if local.is_empty() {
                for p in &entry.profiles {
                    work.removed(p, &url);
                }
                continue;
            }
            let Some(known) = known.filter(|k| js::truthy(k)) else {
                #[expect(clippy::cast_precision_loss, reason = "at most fifty visit times")]
                let n = local.len() as f64;
                values.insert(
                    key,
                    json!({ "t": entry.title, "n": js::number(n), "vt": times_value(&local) }),
                );
                continue;
            };
            let known_times = known_visits(known);
            let oldest = oldest_kept(&known_times);
            if !local
                .iter()
                .any(|t| *t >= oldest && !near(&known_times, *t))
            {
                continue;
            }
            let vt = union_times(&known_times, &local);
            let title = if entry.title.is_empty() {
                js::as_str(js::field(known, "t"))
                    .unwrap_or_default()
                    .to_owned()
            } else {
                entry.title
            };
            let known_n = js::field(known, "n").and_then(Value::as_f64).unwrap_or(0.0);
            #[expect(clippy::cast_precision_loss, reason = "at most fifty visit times")]
            let n = known_n.max(local.len() as f64).max(vt.len() as f64);
            values.insert(
                key,
                json!({ "t": title, "n": js::number(n), "vt": times_value(&vt) }),
            );
        }
        let kept: HashSet<String> = values.keys().cloned().collect();
        Some(Extraction::of(values).ignoring(move |k| !kept.contains(k)))
    }

    fn edited_at(&self, value: &Value) -> Option<Millis> {
        let last = last_visit_of(Some(value));
        (!last.is_nan()).then(|| js::millis_of(last))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let now = float(records.now);
        let cleared = cleared_ranges(records.state(), records.now);
        let mut work = self.work.lock();
        for key in changed {
            let url = key.get(2..).unwrap_or_default().to_owned();
            if let Some(value) = visible.get(key).filter(|v| js::truthy(v)) {
                let list = js::field(value, "vt")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let times = kept_times(&list);
                let oldest = oldest_kept(&times);
                let mine = work
                    .visited
                    .get(&self.scope)
                    .and_then(|m| m.get(&url))
                    .map(|n| n.0);
                let floor = work
                    .floors
                    .get(&self.scope)
                    .map_or(f64::NEG_INFINITY, |f| floor_of(f, &url));
                if let Some(mine) = mine
                    && mine >= oldest
                    && mine > floor
                    && !is_cleared_ms(&cleared, js::millis_of(mine))
                    && !near(&times, mine)
                {
                    work.due
                        .entry(self.scope.clone())
                        .or_default()
                        .insert(url, true);
                }
                continue;
            }
            let tombstone = records.record(key);
            let before = records.base(key);
            if tombstone.is_none()
                && before.as_ref().is_some_and(js::truthy)
                && last_visit_of(before.as_ref()) < now - float(HISTORY_WINDOW_MS)
            {
                continue;
            }
            let deleted_at = tombstone.map_or(now, |t| float(hlc_wall(&t.h))).min(now);
            let floors = work.floors.entry(self.scope.clone()).or_default();
            if deleted_at > floor_of(floors, &url) {
                floors.insert(url.clone(), Num(deleted_at));
            }
            for p in self.profiles.clone() {
                work.removed(&p, &url);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_never_sends_a_visit_cleared_on_a_computer_and_keeps_its_own_row() {
        let url = "https://a.example/";
        let key = format!("h:{url}");
        let mut state = ScopeState::default();
        let mut put = |key: &str, v: Value| {
            let record = sync_merge::SyncRecord {
                h: String::new(),
                o: ("AAAA".into(), 1),
                v,
            };
            state.put_record(key, record);
        };
        put(&key, json!({ "t": "A", "vt": [200], "n": 1 }));
        put("h:cleared:50-150", json!({ "from": 50, "to": 150 }));
        for (mine, sent) in [
            (vec![100.0], None),
            (vec![100.0, 200.0], None),
            (vec![100.0, 300.0], Some(json!([200, 300]))),
            (vec![50.0, 150.0, 151.0], Some(json!([151, 200]))),
        ] {
            let work = Shared::default();
            let mut adapter = HistoryAdapter {
                scope: "p:x".into(),
                visits: vec![ProfileVisit {
                    profile: "x".into(),
                    visit: LocalVisit {
                        u: url.into(),
                        t: "A".into(),
                        vt: mine.clone(),
                        p: None,
                    },
                }],
                profiles: vec!["x".into()],
                work: work.clone(),
                has_visits: true,
                pulled: true,
                extracts: 0,
            };
            let found = adapter.extract(&ExtractContext::new(&state, 400));
            assert!(found.is_some(), "{mine:?}");
            let vt = found.and_then(|found| Some(found.values.get(&key)?["vt"].clone()));
            assert_eq!(vt, sent, "{mine:?}");
            assert!(work.lock().removals.is_empty(), "{mine:?}");
        }
    }

    #[test]
    fn visit_times_merge_within_a_millisecond_and_keep_the_newest_fifty() {
        assert_eq!(union_times(&[1.0, 2.0, 5.0], &[3.0]), vec![1.0, 3.0, 5.0]);
        let many: Vec<f64> = (0..80).map(|i| f64::from(i) * 10.0).collect();
        let kept = union_times(&many, &[]);
        assert_eq!(kept.len(), MAX_VISIT_TIMES);
        assert_eq!(kept.first().copied(), Some(300.0));
    }
}
