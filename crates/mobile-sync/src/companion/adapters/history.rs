use super::{
    HISTORY_WINDOW_MS, LocalVisit, MAX_VISIT_TIMES, Shared, float, is_web_url, last_visit_of,
};
use crate::companion::state::{Num, Stamps};
use crate::js;
use serde_json::{Value, json};
use std::collections::HashSet;
use sync_merge::scope::ApplyRecords;
use sync_merge::{Adapter, ExtractContext, Extraction, IndexMap, IndexSet, Millis, hlc_wall};

use sync_protocol::history::{near_f64 as near, union_times_f64 as union_times};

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

fn cleared_through(value: &Value, now: f64) -> Option<f64> {
    let through = float(value.get("clearedThrough")?.as_i64()?);
    let times = value.get("vt")?.as_array()?;
    (through > 0.0
        && through <= now
        && !times.is_empty()
        && times
            .iter()
            .all(|v| js::finite(v).is_some_and(|at| at > through)))
    .then_some(through)
}

fn with_cutoff(mut value: Value, cutoff: Option<f64>) -> Value {
    if let Some(cutoff) = cutoff
        && let Some(fields) = value.as_object_mut()
    {
        fields.insert("clearedThrough".into(), js::number(cutoff));
    }
    value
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
            let cutoff = known
                .and_then(|value| cleared_through(value, now))
                .filter(|at| entry.times.contains(at) || entry.times.iter().all(|time| time > at));
            let floor = floor_of(floors, &url).max(cutoff.unwrap_or(f64::NEG_INFINITY));
            let fresh: Vec<f64> = entry.times.iter().copied().filter(|t| *t > floor).collect();
            let local = union_times(&[], &fresh);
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
            let value = json!({ "t": title, "n": js::number(n), "vt": times_value(&vt) });
            values.insert(key, with_cutoff(value, cutoff));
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
                if let Some(cutoff) = cleared_through(value, now)
                    && mine == Some(cutoff)
                {
                    let floors = work.floors.entry(self.scope.clone()).or_default();
                    if cutoff > floor_of(floors, &url) {
                        floors.insert(url.clone(), Num(cutoff));
                        for profile in &self.profiles {
                            work.removed(profile, &url);
                        }
                    }
                }
                let floor = work
                    .floors
                    .get(&self.scope)
                    .map_or(f64::NEG_INFINITY, |f| floor_of(f, &url));
                if let Some(mine) = mine
                    && mine >= oldest
                    && mine > floor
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
    fn a_phone_publishing_a_later_visit_keeps_the_deletion() {
        let url = "https://a.example/";
        let key = format!("h:{url}");
        let mut state = sync_merge::ScopeState::default();
        state.put_record(
            &key,
            sync_merge::SyncRecord {
                h: String::new(),
                o: ("AAAA".into(), 1),
                v: json!({"t":"A", "vt":[200], "n":1, "clearedThrough":100}),
            },
        );
        let mut adapter = HistoryAdapter {
            scope: "p:x".into(),
            visits: vec![ProfileVisit {
                profile: "x".into(),
                visit: LocalVisit {
                    u: url.into(),
                    t: "A".into(),
                    vt: vec![100.0, 300.0],
                    p: None,
                },
            }],
            profiles: vec!["x".into()],
            work: Shared::default(),
            has_visits: true,
            pulled: true,
            extracts: 0,
        };
        let values = adapter
            .extract(&ExtractContext::new(&state, 400))
            .map(|e| e.values);
        assert_eq!(
            values.as_ref().and_then(|v| v.get(&key)),
            Some(&json!({"t":"A", "vt":[200,300], "n":2, "clearedThrough":100})),
        );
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
