use super::state::{
    Ack, BookmarkOp, BookmarkOpKind, LoginValue, Num, PendingLogin, PendingSend, Stamps,
};
use crate::js;
use ardia_sync_merge::scope::ApplyRecords;
use ardia_sync_merge::{
    Adapter, ExtractContext, Extraction, IndexMap, IndexSet, Millis, assign_positions, hlc_wall,
    js_json,
};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const DAY_MS: i64 = 86_400_000;
pub const HISTORY_WINDOW_MS: i64 = 90 * DAY_MS;
pub const SEND_LIFETIME_MS: i64 = 7 * DAY_MS;
pub const MAX_DEVICE_TABS: usize = 30;
pub const MAX_VISIT_TIMES: usize = 50;
const SAME_VISIT_MS: f64 = 1.0;

fn lenient_number<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    Ok(Value::deserialize(deserializer)?
        .as_f64()
        .unwrap_or(f64::NAN))
}

fn lenient_numbers<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<f64>, D::Error> {
    let values = Vec::<Value>::deserialize(deserializer)?;
    Ok(values
        .iter()
        .map(|v| v.as_f64().unwrap_or(f64::NAN))
        .collect())
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LocalTab {
    pub u: String,
    pub t: String,
    #[serde(deserialize_with = "lenient_number")]
    pub at: f64,
    #[serde(default)]
    pub p: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LocalVisit {
    pub u: String,
    pub t: String,
    #[serde(deserialize_with = "lenient_numbers")]
    pub vt: Vec<f64>,
    #[serde(default)]
    pub p: Option<String>,
}

#[derive(Debug, Default)]
pub struct Work {
    pub sends: Vec<PendingSend>,
    pub acks: Vec<Ack>,
    pub bookmarks: Vec<BookmarkOp>,
    pub logins: Vec<PendingLogin>,
    pub floors: IndexMap<String, Stamps>,
    pub visited: IndexMap<String, Stamps>,
    pub due: IndexMap<String, IndexMap<String, bool>>,
    pub removals: IndexMap<String, Vec<String>>,
    pub(crate) removing: HashMap<String, HashSet<String>>,
}

impl Work {
    pub fn removed(&mut self, profile: &str, url: &str) {
        let list = self.removals.entry(profile.to_owned()).or_default();
        let listed = self
            .removing
            .entry(profile.to_owned())
            .or_insert_with(|| list.iter().cloned().collect());
        if listed.insert(url.to_owned()) {
            list.push(url.to_owned());
        }
    }
}

pub type Shared = Arc<Mutex<Work>>;

pub fn is_web_url(url: &str) -> bool {
    let lower = |n: usize| url.get(..n).map(str::to_ascii_lowercase);
    lower(7).as_deref() == Some("http://") || lower(8).as_deref() == Some("https://")
}

pub fn last_visit_of(value: Option<&Value>) -> f64 {
    let Some(times) = value
        .filter(|v| js::truthy(v))
        .and_then(|v| js::field(v, "vt"))
        .and_then(Value::as_array)
    else {
        return 0.0;
    };
    times.iter().fold(0.0, |m, t| js::max(m, js::to_number(t)))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "millisecond times are far below 2^53"
)]
fn float(ms: Millis) -> f64 {
    ms as f64
}

pub fn history_expired(key: &str, value: &Value, now: Millis) -> bool {
    key.starts_with("h:") && last_visit_of(Some(value)) < float(now - HISTORY_WINDOW_MS)
}

pub fn day_of(at: Millis) -> String {
    let days = at.div_euclid(DAY_MS);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let iso = if (0..=9999).contains(&year) {
        format!("{year:04}-{month:02}-{day:02}")
    } else {
        let sign = if year < 0 { '-' } else { '+' };
        format!("{sign}{:06}-{month:02}-{day:02}", year.unsigned_abs())
    };
    iso.chars().take(10).filter(|c| *c != '-').collect()
}

fn ghost_keys(prefix: &str, ghosts: &[String]) -> HashSet<String> {
    ghosts.iter().map(|g| format!("{prefix}{g}")).collect()
}

pub struct DeviceAdapter {
    key: String,
    name: String,
    retiring: bool,
    old: Arc<HashSet<String>>,
}

impl DeviceAdapter {
    pub fn new(device: &str, name: &str, retiring: bool, ghosts: &[String]) -> DeviceAdapter {
        DeviceAdapter {
            key: format!("dev:{device}"),
            name: name.to_owned(),
            retiring,
            old: Arc::new(ghost_keys("dev:", ghosts)),
        }
    }
}

impl Adapter for DeviceAdapter {
    fn prefix(&self) -> &'static str {
        "dev:"
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let mut values = IndexMap::new();
        if !self.retiring {
            values.insert(
                self.key.clone(),
                json!({ "n": self.name, "k": "phone", "f": ["send"], "s": day_of(cx.now) }),
            );
        }
        let key = self.key.clone();
        let old = Arc::clone(&self.old);
        Some(Extraction::of(values).ignoring(move |k| k != key && !old.contains(k)))
    }

    fn apply(
        &mut self,
        _: &IndexMap<String, Value>,
        _: &IndexSet<String>,
        _: &ApplyRecords,
    ) -> bool {
        true
    }
}

pub struct DeviceTabsAdapter {
    key: String,
    name: String,
    tabs: Option<Vec<LocalTab>>,
    retiring: bool,
    old: Arc<HashSet<String>>,
}

impl DeviceTabsAdapter {
    pub fn new(
        device: &str,
        name: &str,
        tabs: Option<Vec<LocalTab>>,
        retiring: bool,
        ghosts: &[String],
    ) -> DeviceTabsAdapter {
        DeviceTabsAdapter {
            key: format!("tabs:{device}"),
            name: name.to_owned(),
            tabs,
            retiring,
            old: Arc::new(ghost_keys("tabs:", ghosts)),
        }
    }
}

impl Adapter for DeviceTabsAdapter {
    fn prefix(&self) -> &'static str {
        "tabs:"
    }

    fn extract(&mut self, _: &ExtractContext) -> Option<Extraction> {
        let key = self.key.clone();
        let old = Arc::clone(&self.old);
        let ignore = move |k: &str| k != key && !old.contains(k);
        if self.retiring {
            return Some(Extraction::of(IndexMap::new()).ignoring(ignore));
        }
        let Some(tabs) = &self.tabs else {
            if self.old.is_empty() {
                return None;
            }
            let old = Arc::clone(&self.old);
            return Some(Extraction::of(IndexMap::new()).ignoring(move |k| !old.contains(k)));
        };
        let mut recent: Vec<&LocalTab> = tabs.iter().filter(|t| is_web_url(&t.u)).collect();
        recent.sort_by(|a, z| z.at.total_cmp(&a.at));
        let list: Vec<Value> = recent
            .into_iter()
            .take(MAX_DEVICE_TABS)
            .map(|t| json!({ "u": t.u, "t": t.t }))
            .collect();
        let mut values = IndexMap::new();
        values.insert(
            self.key.clone(),
            json!({ "n": self.name, "k": "phone", "tabs": list }),
        );
        Some(Extraction::of(values).ignoring(ignore))
    }

    fn apply(
        &mut self,
        _: &IndexMap<String, Value>,
        _: &IndexSet<String>,
        _: &ApplyRecords,
    ) -> bool {
        true
    }
}

fn near(times: &[f64], t: f64) -> bool {
    times.iter().any(|k| (k - t).abs() <= SAME_VISIT_MS)
}

fn union_times(a: &[f64], b: &[f64]) -> Vec<f64> {
    let mut all: Vec<f64> = a.iter().chain(b).copied().collect();
    all.sort_by(f64::total_cmp);
    let mut out: Vec<f64> = Vec::new();
    for t in all {
        if out.last().is_none_or(|last| t - last > SAME_VISIT_MS) {
            out.push(t);
        }
    }
    let skip = out.len().saturating_sub(MAX_VISIT_TIMES);
    out.split_off(skip)
}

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
            let floor = floor_of(floors, &url);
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
            let known_list: Vec<Value> = js::field(known, "vt")
                .and_then(Value::as_array)
                .map_or_default(|l| {
                    l.iter()
                        .filter(|t| js::finite(t).is_some())
                        .cloned()
                        .collect()
                });
            let known_times = kept_times(&known_list);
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

pub struct SendsAdapter {
    pub scope: String,
    pub work: Shared,
}

fn drop_from<T>(
    list: &mut Vec<T>,
    scope: &str,
    keys: &HashSet<String>,
    of: impl Fn(&T) -> (&str, &str),
) {
    if !keys.is_empty() {
        list.retain(|x| {
            let (s, k) = of(x);
            s != scope || !keys.contains(k)
        });
    }
}

fn drop_sends(work: &mut Work, scope: &str, keys: &HashSet<String>) {
    drop_from(&mut work.sends, scope, keys, |s| (&s.scope, &s.key));
    drop_from(&mut work.acks, scope, keys, |a| (&a.scope, &a.key));
}

impl Adapter for SendsAdapter {
    fn prefix(&self) -> &'static str {
        "send:"
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let now = float(cx.now);
        let mut values = IndexMap::new();
        let mut tombstones = HashSet::new();
        let mut gone = HashSet::new();
        let mut work = self.work.lock();
        for s in work.sends.iter().filter(|s| s.scope == self.scope) {
            let record = cx.remote(&s.key);
            let at = js::field(&s.value, "at").map_or(f64::NAN, js::to_number);
            if record.is_some_and(Value::is_null) {
                gone.insert(s.key.clone());
            } else if now - at >= float(SEND_LIFETIME_MS) {
                if record.is_none() {
                    gone.insert(s.key.clone());
                } else {
                    tombstones.insert(s.key.clone());
                }
            } else {
                values.insert(s.key.clone(), s.value.clone());
            }
        }
        for a in work.acks.iter().filter(|a| a.scope == self.scope) {
            if cx.remote(&a.key).is_none_or(Value::is_null) {
                gone.insert(a.key.clone());
            } else {
                tombstones.insert(a.key.clone());
            }
        }
        drop_sends(&mut work, &self.scope, &gone);
        drop(work);
        let shared = Arc::clone(&self.work);
        let scope = self.scope.clone();
        let tombstones = Arc::new(tombstones);
        let ignored = Arc::clone(&tombstones);
        Some(
            Extraction::of(values)
                .ignoring(move |k| !ignored.contains(k))
                .on_published(move |keys| {
                    let published: HashSet<String> = keys
                        .iter()
                        .filter(|k| tombstones.contains(*k))
                        .cloned()
                        .collect();
                    drop_sends(&mut shared.lock(), &scope, &published);
                }),
        )
    }

    fn apply(
        &mut self,
        _: &IndexMap<String, Value>,
        _: &IndexSet<String>,
        _: &ApplyRecords,
    ) -> bool {
        true
    }
}

pub struct LoginsAdapter {
    pub scope: String,
    pub work: Shared,
}

fn same_login(record: Option<&Value>, value: &LoginValue) -> bool {
    record
        .filter(|r| js::truthy(r) && r.is_object())
        .is_some_and(|r| {
            js::as_str(js::field(r, "o")) == Some(value.o.as_str())
                && js::as_str(js::field(r, "u")) == Some(value.u.as_str())
                && js::as_str(js::field(r, "s")) == Some(value.s.as_str())
        })
}

fn drop_logins(work: &mut Work, scope: &str, keys: &HashSet<String>) {
    work.logins
        .retain(|l| l.scope != scope || !keys.contains(&l.key));
}

impl Adapter for LoginsAdapter {
    fn prefix(&self) -> &'static str {
        "pws:"
    }

    fn publish_after_pull(&self) -> bool {
        true
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let mut values = IndexMap::new();
        let mut settled = HashSet::new();
        let mut work = self.work.lock();
        for l in work.logins.iter().filter(|l| l.scope == self.scope) {
            if same_login(cx.remote(&l.key), &l.value) || cx.stamp(&l.key) != l.seen.as_deref() {
                settled.insert(l.key.clone());
            } else {
                values.insert(
                    l.key.clone(),
                    json!({ "o": l.value.o, "u": l.value.u, "s": l.value.s }),
                );
            }
        }
        if !settled.is_empty() {
            drop_logins(&mut work, &self.scope, &settled);
        }
        drop(work);
        let kept: HashSet<String> = values.keys().cloned().collect();
        let shared = Arc::clone(&self.work);
        let scope = self.scope.clone();
        Some(
            Extraction::of(values)
                .ignoring(move |k| !kept.contains(k))
                .on_published(move |keys| drop_logins(&mut shared.lock(), &scope, keys)),
        )
    }

    fn apply(
        &mut self,
        _: &IndexMap<String, Value>,
        _: &IndexSet<String>,
        _: &ApplyRecords,
    ) -> bool {
        true
    }
}

pub struct BookmarksAdapter {
    pub scope: String,
    pub work: Shared,
}

fn drop_bookmarks(work: &mut Work, scope: &str, keys: &HashSet<String>) {
    drop_from(&mut work.bookmarks, scope, keys, |o| (&o.scope, &o.key));
}

impl Adapter for BookmarksAdapter {
    fn prefix(&self) -> &'static str {
        "bm:"
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let mut work = self.work.lock();
        if !work.bookmarks.iter().any(|o| o.scope == self.scope) {
            return Some(Extraction::of(IndexMap::new()).ignoring(|_| true));
        }
        let view: Vec<(&String, &Value)> = cx
            .state()
            .records
            .iter()
            .filter(|(k, r)| k.starts_with("bm:") && !r.v.is_null())
            .map(|(k, r)| (k, &r.v))
            .collect();
        let mut children: HashMap<String, Vec<String>> = HashMap::new();
        for (k, v) in &view {
            if let Some(parent) = js::as_str(js::field(v, "p")) {
                children
                    .entry(parent.to_owned())
                    .or_default()
                    .push(k.get(3..).unwrap_or_default().to_owned());
            }
        }
        let mut other: Vec<(String, String)> = view
            .iter()
            .filter_map(|(k, v)| {
                (js::as_str(js::field(v, "p")) == Some("other"))
                    .then(|| js::as_str(js::field(v, "pos")).map(|p| (p.to_owned(), (*k).clone())))
                    .flatten()
            })
            .collect();
        other.sort_by(|a, z| js::order(&a.0, &z.0).then_with(|| js::order(&a.1, &z.1)));
        let mut positions: Vec<String> = other.into_iter().map(|(p, _)| p).collect();
        let mut values: IndexMap<String, Value> = IndexMap::new();
        let mut deletes: IndexSet<String> = IndexSet::new();
        let mut settled = HashSet::new();
        for o in work.bookmarks.iter_mut().filter(|o| o.scope == self.scope) {
            let key = format!("bm:{}", o.key);
            match o.op {
                BookmarkOpKind::Add => {
                    let Some(value) = o.value.as_mut().and_then(Value::as_object_mut) else {
                        settled.insert(o.key.clone());
                        continue;
                    };
                    if !value.contains_key("pos") {
                        let mut existing: Vec<Option<&str>> =
                            positions.iter().map(|p| Some(p.as_str())).collect();
                        existing.push(None);
                        let pos = assign_positions(&existing).pop().unwrap_or_default();
                        value.insert("pos".into(), Value::String(pos.clone()));
                        positions.push(pos);
                    }
                    let value = Value::Object(value.clone());
                    let record = cx.remote(&key);
                    if record.is_some_and(|r| r.is_null() || js_json(r) == js_json(&value)) {
                        settled.insert(o.key.clone());
                        continue;
                    }
                    values.insert(key, value);
                }
                BookmarkOpKind::Remove => {
                    if cx.remote(&key).is_none_or(Value::is_null) || cx.base_json(&key).is_none() {
                        settled.insert(o.key.clone());
                        continue;
                    }
                    let mut stack = vec![o.key.clone()];
                    while let Some(at) = stack.pop() {
                        if !deletes.insert(format!("bm:{at}")) {
                            continue;
                        }
                        stack.extend(children.get(&at).into_iter().flatten().cloned());
                    }
                }
            }
        }
        for k in &deletes {
            values.shift_remove(k);
        }
        if !settled.is_empty() {
            drop_bookmarks(&mut work, &self.scope, &settled);
        }
        drop(work);
        let kept: HashSet<String> = values.keys().cloned().chain(deletes).collect();
        let shared = Arc::clone(&self.work);
        let scope = self.scope.clone();
        Some(
            Extraction::of(values)
                .ignoring(move |k| !kept.contains(k))
                .on_published(move |keys| {
                    let published: HashSet<String> = keys
                        .iter()
                        .map(|k| k.get(3..).unwrap_or_default().to_owned())
                        .collect();
                    drop_bookmarks(&mut shared.lock(), &scope, &published);
                }),
        )
    }

    fn apply(
        &mut self,
        _: &IndexMap<String, Value>,
        _: &IndexSet<String>,
        _: &ApplyRecords,
    ) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_follow_the_utc_calendar() {
        assert_eq!(day_of(0), "19700101");
        assert_eq!(day_of(-1), "19691231");
        assert_eq!(day_of(951_782_400_000), "20000229");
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
