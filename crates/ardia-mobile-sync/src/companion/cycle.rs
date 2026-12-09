use super::adapters::{
    BookmarksAdapter, DeviceAdapter, DeviceTabsAdapter, HISTORY_WINDOW_MS, HistoryAdapter,
    LocalTab, LocalVisit, LoginsAdapter, ProfileVisit, SendsAdapter, Shared, Work, history_expired,
    is_web_url,
};
use super::legacy::from_legacy_url;
use super::state::{
    Ack, BookmarkOp, BookmarkOpKind, Companion, CompanionError, CompanionState, Num, PendingSend,
    Saved,
};
use super::view::{View, build_view, data_owner, default_profile_id, live_profiles, visible};
use crate::clock;
use crate::host::{ChainStatus, Host, HostTransport};
use crate::js;
use ardia_sync_merge::scope::log_payload;
use ardia_sync_merge::{
    Adapter, Clock, IndexMap, IndexSet, LogFile, Millis, ScopeOptions, SyncScopeArgs,
    TransportError, js_json, sync_scope,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;

const APP: &str = "app";
const GHOST_MS: f64 = 30.0 * 86_400_000.0;
const SEND_KEY_KEPT_MS: f64 = 8.0 * 86_400_000.0;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CycleInput {
    pub name: String,
    #[serde(default)]
    pub now: Option<Millis>,
    #[serde(default)]
    pub retiring: bool,
    #[serde(default)]
    pub tabs: Option<Vec<LocalTab>>,
    #[serde(default)]
    pub visits: Option<Vec<LocalVisit>>,
    #[serde(default)]
    pub fetched_due: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Received {
    pub profile: String,
    pub key: String,
    pub u: String,
    pub t: String,
    pub from: String,
    pub from_name: Option<String>,
    pub at: Num,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removal {
    pub profile: String,
    pub urls: Vec<String>,
    pub unassigned: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CycleOutput {
    pub status: ChainStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<View>,
    pub received: Vec<Received>,
    pub history_removed: Vec<Removal>,
    pub visits_due: Vec<String>,
    pub published: usize,
    pub changed: usize,
    pub pending: u64,
    pub saved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Mutation {
    pub saved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing: Option<bool>,
}

impl Mutation {
    pub const REFUSED: Mutation = Mutation {
        saved: false,
        refused: Some(true),
        existing: None,
    };

    pub fn saved(saved: bool) -> Mutation {
        Mutation {
            saved,
            refused: None,
            existing: None,
        }
    }
}

fn profile_scope(sync_id: &str) -> String {
    format!("p:{sync_id}")
}

#[expect(
    clippy::cast_precision_loss,
    reason = "millisecond times are far below 2^53"
)]
fn float(ms: Millis) -> f64 {
    ms as f64
}

fn removals_of(c: &CompanionState) -> Vec<Removal> {
    let fallback = default_profile_id(&live_profiles(c.scopes.get(APP)));
    let mut out: Vec<Removal> = c
        .removals
        .iter()
        .filter(|(_, urls)| !urls.is_empty())
        .map(|(profile, urls)| {
            let mut urls = urls.clone();
            urls.sort_by(|a, b| js::order(a, b));
            Removal {
                profile: profile.clone(),
                urls,
                unassigned: fallback.as_deref() == Some(profile.as_str()),
            }
        })
        .collect();
    out.sort_by(|a, z| js::order(&a.profile, &z.profile));
    out
}

fn due_of(c: &CompanionState) -> Vec<String> {
    let mut out: Vec<String> = c
        .due
        .values()
        .flat_map(|urls| urls.keys().cloned())
        .collect::<IndexSet<_>>()
        .into_iter()
        .collect();
    out.sort_by(|a, b| js::order(a, b));
    out
}

fn forget_old_sends(c: &mut CompanionState, now: f64) {
    c.sent.retain(|_, at| {
        (now - at.0).partial_cmp(&SEND_KEY_KEPT_MS) != Some(std::cmp::Ordering::Greater)
    });
}

fn take_work(c: &mut CompanionState) -> Shared {
    Arc::new(Mutex::new(Work {
        sends: std::mem::take(&mut c.sends),
        acks: std::mem::take(&mut c.acks),
        bookmarks: std::mem::take(&mut c.bookmarks),
        logins: std::mem::take(&mut c.logins),
        floors: std::mem::take(&mut c.floors),
        visited: std::mem::take(&mut c.visited),
        due: std::mem::take(&mut c.due),
        removals: std::mem::take(&mut c.removals),
        ..Work::default()
    }))
}

fn put_work(c: &mut CompanionState, work: &Shared) {
    let mut w = work.lock();
    c.sends = std::mem::take(&mut w.sends);
    c.acks = std::mem::take(&mut w.acks);
    c.bookmarks = std::mem::take(&mut w.bookmarks);
    c.logins = std::mem::take(&mut w.logins);
    c.floors = std::mem::take(&mut w.floors);
    c.visited = std::mem::take(&mut w.visited);
    c.due = std::mem::take(&mut w.due);
    c.removals = std::mem::take(&mut w.removals);
}

struct Run<'a> {
    host: &'a dyn Host,
    clock: Clock,
    device: String,
    now: Millis,
    retiring: bool,
    published: usize,
    changed: usize,
    pending: u64,
}

impl Run<'_> {
    fn scope(
        &mut self,
        c: &mut CompanionState,
        scope: &str,
        mut adapters: Vec<Box<dyn Adapter + '_>>,
        profile: bool,
    ) -> Result<(), TransportError> {
        let state = c.scopes.entry(scope.to_owned()).or_default();
        let passes = if self.retiring && !state.joined { 2 } else { 1 };
        let transport = HostTransport { host: self.host };
        let now = self.now;
        let now_fn = move || now;
        let expired = |key: &str, value: &Value, at: Millis| history_expired(key, value, at);
        let host = self.host;
        let mut remaining = 0;
        for _ in 0..passes {
            let persist = move |batches: &[LogFile]| -> Result<(), TransportError> {
                let payloads: Vec<String> = batches.iter().map(log_payload).collect();
                host.persist_journal(scope, &payloads)
                    .map_err(|_| TransportError::Failed("couldn't save the sync journal".into()))
            };
            let options = ScopeOptions {
                persist: Some(Box::new(persist)),
                compact_after_files: usize::MAX,
                expired: profile.then_some(&expired as &dyn Fn(&str, &Value, Millis) -> bool),
                ..ScopeOptions::default()
            };
            let result = sync_scope(SyncScopeArgs {
                scope,
                state,
                transport: &transport,
                adapters: &mut adapters,
                clock: &mut self.clock,
                device: &self.device,
                now: &now_fn,
                options,
            })?;
            self.published += result.published;
            self.changed += result.changed;
            remaining = result.pending;
        }
        self.pending += remaining;
        state
            .unapplied
            .retain(|k| adapters.iter().any(|a| k.starts_with(a.prefix())));
        c.pulled.insert(scope.to_owned(), true);
        Ok(())
    }
}

fn profile_of(
    profiles: &IndexMap<String, Value>,
    fallback: Option<&String>,
    p: Option<&String>,
) -> Option<String> {
    p.filter(|p| !p.is_empty() && profiles.contains_key(*p))
        .or(fallback)
        .cloned()
}

fn prune_queued_logins(c: &mut CompanionState, work: &Shared, now: f64) {
    let app = c.scopes.get(APP);
    let profiles = live_profiles(app);
    work.lock().logins.retain(|l| {
        now - l.at.0 < float(super::logins::LOGIN_SAVE_LIFETIME_MS)
            && profiles.contains_key(&l.profile)
            && profile_scope(&data_owner(app, &l.profile)) == l.scope
    });
}

#[expect(
    clippy::too_many_lines,
    reason = "mirrors the TypeScript cycle step by step"
)]
fn scopes_run(
    c: &mut CompanionState,
    work: &Shared,
    input: &CycleInput,
    run: &mut Run,
) -> Result<(), TransportError> {
    let ghosts: Vec<String> = c.ghosts.iter().map(|g| g.id.clone()).collect();
    let device = run.device.clone();
    let now = float(run.now);
    run.scope(
        c,
        APP,
        vec![Box::new(DeviceAdapter::new(
            &device,
            &input.name,
            run.retiring,
            &ghosts,
        ))],
        false,
    )?;
    prune_queued_logins(c, work, now);
    if run.retiring {
        let profile_scopes: Vec<String> = c
            .scopes
            .keys()
            .filter(|s| s.starts_with("p:"))
            .cloned()
            .collect();
        for scope in profile_scopes {
            let adapters: Vec<Box<dyn Adapter>> = vec![
                Box::new(DeviceTabsAdapter::new(
                    &device,
                    &input.name,
                    Some(Vec::new()),
                    true,
                    &ghosts,
                )),
                Box::new(LoginsAdapter {
                    scope: scope.clone(),
                    work: Arc::clone(work),
                }),
            ];
            run.scope(c, &scope, adapters, true)?;
        }
        return Ok(());
    }
    let app = c.scopes.get(APP);
    let profiles = live_profiles(app);
    let fallback = default_profile_id(&profiles);
    let owner: IndexMap<String, String> = profiles
        .keys()
        .map(|id| (id.clone(), data_owner(app, id)))
        .collect();
    let mut tabs_of: IndexMap<String, Vec<LocalTab>> = IndexMap::new();
    for t in input.tabs.iter().flatten() {
        if let Some(p) = profile_of(&profiles, fallback.as_ref(), t.p.as_ref()) {
            tabs_of.entry(p).or_default().push(t.clone());
        }
    }
    let mut visits_of: IndexMap<String, Vec<ProfileVisit>> = IndexMap::new();
    {
        let mut w = work.lock();
        for v in input.visits.iter().flatten() {
            let Some(p) = profile_of(&profiles, fallback.as_ref(), v.p.as_ref()) else {
                continue;
            };
            let o = owner.get(&p).cloned().unwrap_or_else(|| p.clone());
            visits_of.entry(o.clone()).or_default().push(ProfileVisit {
                visit: v.clone(),
                profile: p,
            });
            let newest =
                v.vt.iter()
                    .filter(|t| t.is_finite())
                    .fold(f64::NEG_INFINITY, |m, t| m.max(*t));
            let mine = w.visited.entry(profile_scope(&o)).or_default();
            if newest.is_finite() && newest > mine.get(&v.u).map_or(f64::NEG_INFINITY, |n| n.0) {
                mine.insert(v.u.clone(), Num(newest));
            }
        }
    }
    let mut ids: Vec<String> = profiles.keys().cloned().collect();
    ids.sort_by(|a, b| js::order(a, b));
    for id in &ids {
        let scope = profile_scope(id);
        let owns_data = owner.get(id) == Some(id);
        {
            let mut w = work.lock();
            let floors = w.floors.entry(scope.clone()).or_default();
            floors.retain(|_, at| {
                at.0.partial_cmp(&(now - float(HISTORY_WINDOW_MS)))
                    != Some(std::cmp::Ordering::Less)
            });
            let mine = w.visited.entry(scope.clone()).or_default();
            mine.retain(|_, at| {
                at.0.partial_cmp(&(now - float(HISTORY_WINDOW_MS)))
                    != Some(std::cmp::Ordering::Less)
            });
        }
        c.scopes.entry(scope.clone()).or_default();
        let tabs = input
            .tabs
            .as_ref()
            .map(|_| tabs_of.get(id).cloned().unwrap_or_default());
        let mut adapters: Vec<Box<dyn Adapter>> = vec![
            Box::new(DeviceTabsAdapter::new(
                &device,
                &input.name,
                tabs,
                false,
                &ghosts,
            )),
            Box::new(SendsAdapter {
                scope: scope.clone(),
                work: Arc::clone(work),
            }),
        ];
        if owns_data {
            let mut sharing: Vec<String> = ids
                .iter()
                .filter(|p| owner.get(*p) == Some(id))
                .cloned()
                .collect();
            sharing.sort_by(|a, b| js::order(a, b));
            adapters.push(Box::new(HistoryAdapter {
                scope: scope.clone(),
                visits: visits_of.shift_remove(id).unwrap_or_default(),
                profiles: sharing,
                work: Arc::clone(work),
                has_visits: input.visits.is_some(),
                pulled: c.pulled.get(&scope).copied().unwrap_or(false),
                extracts: 0,
            }));
            adapters.push(Box::new(BookmarksAdapter {
                scope: scope.clone(),
                work: Arc::clone(work),
            }));
            adapters.push(Box::new(LoginsAdapter {
                scope: scope.clone(),
                work: Arc::clone(work),
            }));
        }
        run.scope(c, &scope, adapters, true)?;
        let mut w = work.lock();
        if w.floors.get(&scope).is_some_and(IndexMap::is_empty) {
            w.floors.shift_remove(&scope);
        }
        if w.visited.get(&scope).is_some_and(IndexMap::is_empty) {
            w.visited.shift_remove(&scope);
        }
    }
    let fetched: HashSet<&String> = input.fetched_due.iter().collect();
    let mut w = work.lock();
    let Work { due, visited, .. } = &mut *w;
    for (scope, urls) in due.iter_mut() {
        let mine = visited.get(scope);
        urls.retain(|url, _| !fetched.contains(url) && mine.is_some_and(|m| m.contains_key(url)));
    }
    due.retain(|_, urls| !urls.is_empty());
    Ok(())
}

fn received_of(c: &mut CompanionState) -> Vec<Received> {
    let mut received = Vec::new();
    let Some(app) = c.scopes.get(APP) else {
        return received;
    };
    let acked: HashSet<String> = c
        .acks
        .iter()
        .map(|a| format!("{}\n{}", a.scope, a.key))
        .collect();
    let names: IndexMap<String, Option<String>> = visible(app, "dev:")
        .map(|(k, v)| {
            (
                k.get(4..).unwrap_or_default().to_owned(),
                js::as_str(js::field(v, "n")).map(str::to_owned),
            )
        })
        .collect();
    let mut acks = Vec::new();
    for id in live_profiles(Some(app)).keys() {
        let scope = profile_scope(id);
        let Some(state) = c.scopes.get(&scope) else {
            continue;
        };
        for (k, s) in visible(state, "send:") {
            if !js::truthy(s)
                || js::as_str(js::field(s, "to")) != Some(c.device.as_str())
                || js::as_str(js::field(s, "from")) == Some(c.device.as_str())
                || acked.contains(&format!("{scope}\n{k}"))
            {
                continue;
            }
            let Some(u) = js::as_str(js::field(s, "u")).filter(|u| is_web_url(u)) else {
                acks.push(Ack {
                    scope: scope.clone(),
                    key: k.clone(),
                });
                continue;
            };
            let from = js::field(s, "from")
                .filter(|f| !f.is_null())
                .map_or_default(js::string_of);
            let at = js::field(s, "at").map_or(f64::NAN, js::to_number);
            received.push(Received {
                profile: id.clone(),
                key: k.clone(),
                u: u.to_owned(),
                t: js::str_or(js::field(s, "t"), "").to_owned(),
                from_name: names.get(&from).cloned().flatten(),
                from,
                at: Num(if at.is_nan() || at == 0.0 { 0.0 } else { at }),
            });
        }
    }
    c.acks.extend(acks);
    received.sort_by(|a, z| {
        a.at.0
            .total_cmp(&z.at.0)
            .then_with(|| js::order(&a.key, &z.key))
    });
    received
}

impl Companion {
    pub fn cycle(
        &mut self,
        input: &CycleInput,
        host: &dyn Host,
        now: Millis,
    ) -> Result<CycleOutput, CompanionError> {
        let now = input.now.unwrap_or(now);
        let _pinned = clock::pin_now(now);
        let c = self.state_mut()?;
        let history_removed = removals_of(c);
        let visits_due = due_of(c);
        let status = host.chain_status();
        if status != ChainStatus::Ok {
            let saved = self.save(false, host);
            return Ok(CycleOutput {
                status,
                view: None,
                received: Vec::new(),
                history_removed,
                visits_due,
                published: 0,
                changed: 0,
                pending: 0,
                saved,
            });
        }
        let mut run = Run {
            host,
            clock: clock::clock(&c.device, c.clock.as_deref()),
            device: c.device.clone(),
            now,
            retiring: input.retiring,
            published: 0,
            changed: 0,
            pending: 0,
        };
        c.ghosts.retain(|g| float(now) - g.since.0 < GHOST_MS);
        let work = take_work(c);
        let outcome = scopes_run(c, &work, input, &mut run);
        put_work(c, &work);
        outcome?;
        c.clock = Some(run.clock.last());
        forget_old_sends(c, float(now));
        let received = if input.retiring {
            Vec::new()
        } else {
            received_of(c)
        };
        let mut out = CycleOutput {
            status,
            view: None,
            received,
            history_removed: removals_of(c),
            visits_due: due_of(c),
            published: run.published,
            changed: run.changed,
            pending: run.pending,
            saved: false,
        };
        out.saved = self.save(run.published > 0 || run.changed > 0, host);
        if !input.retiring
            && let Some(c) = self.state()
        {
            let view = build_view(&c.scopes, &c.device);
            if self.view_is_new(js_json(&serde_json::to_value(&view).unwrap_or(Value::Null))) {
                out.view = Some(view);
            }
        }
        Ok(out)
    }

    pub fn view(&mut self) -> Result<View, CompanionError> {
        let c = self.state().ok_or(CompanionError::NotLoaded)?;
        let view = build_view(&c.scopes, &c.device);
        self.view_is_new(js_json(&serde_json::to_value(&view).unwrap_or(Value::Null)));
        Ok(view)
    }

    fn is_live(&self, profile: &str) -> bool {
        self.state()
            .is_some_and(|c| live_profiles(c.scopes.get(APP)).contains_key(profile))
    }

    fn scope_for(&self, profile: &str) -> String {
        profile_scope(&data_owner(
            self.state().and_then(|c| c.scopes.get(APP)),
            profile,
        ))
    }

    pub fn send(&mut self, input: &SendInput, host: &dyn Host) -> Result<Mutation, CompanionError> {
        if !self.is_live(&input.profile) {
            self.state_mut()?;
            return Ok(Mutation::REFUSED);
        }
        let c = self.state_mut()?;
        let key = format!("send:{}", input.key);
        forget_old_sends(c, input.at);
        let known = c.sent.contains_key(&key) || c.sends.iter().any(|s| s.key == key);
        c.sent.entry(key.clone()).or_insert(Num(input.at));
        if !known {
            let value = json!({ "u": input.u, "t": input.t, "to": input.to, "from": c.device, "at": js::number(input.at) });
            c.sends.push(PendingSend {
                scope: profile_scope(&input.profile),
                key,
                value,
            });
        }
        Ok(Mutation::saved(self.save(true, host)))
    }

    pub fn removals_done(
        &mut self,
        items: &[RemovalsDone],
        host: &dyn Host,
    ) -> Result<Saved, CompanionError> {
        let c = self.state_mut()?;
        for item in items {
            let done: HashSet<&String> = item.urls.iter().collect();
            let left: Vec<String> = c
                .removals
                .get(&item.profile)
                .into_iter()
                .flatten()
                .filter(|u| !done.contains(u))
                .cloned()
                .collect();
            if left.is_empty() {
                c.removals.shift_remove(&item.profile);
            } else {
                c.removals.insert(item.profile.clone(), left);
            }
        }
        Ok(Saved {
            saved: self.save(true, host),
        })
    }

    pub fn acknowledge(
        &mut self,
        items: &[ProfileKey],
        host: &dyn Host,
    ) -> Result<Saved, CompanionError> {
        let c = self.state_mut()?;
        for item in items {
            let scope = profile_scope(&item.profile);
            if !c.acks.iter().any(|a| a.scope == scope && a.key == item.key) {
                c.acks.push(Ack {
                    scope,
                    key: item.key.clone(),
                });
            }
        }
        Ok(Saved {
            saved: self.save(true, host),
        })
    }

    pub fn add_bookmark(
        &mut self,
        input: &BookmarkInput,
        host: &dyn Host,
    ) -> Result<Mutation, CompanionError> {
        if !self.is_live(&input.profile) {
            self.state_mut()?;
            return Ok(Mutation::REFUSED);
        }
        let scope = self.scope_for(&input.profile);
        let c = self.state_mut()?;
        if has_bookmark_for(c, &scope, &input.u) {
            return Ok(Mutation {
                saved: true,
                refused: None,
                existing: Some(true),
            });
        }
        if !c
            .bookmarks
            .iter()
            .any(|o| o.scope == scope && o.key == input.key)
        {
            let value = json!({ "k": "u", "p": "other", "t": input.t, "u": input.u, "a": js::number(input.at) });
            c.bookmarks.push(BookmarkOp {
                scope,
                op: BookmarkOpKind::Add,
                key: input.key.clone(),
                value: Some(value),
            });
        }
        Ok(Mutation {
            saved: self.save(true, host),
            refused: None,
            existing: Some(false),
        })
    }

    pub fn remove_bookmark(
        &mut self,
        input: &ProfileKey,
        host: &dyn Host,
    ) -> Result<Mutation, CompanionError> {
        if !self.is_live(&input.profile) {
            self.state_mut()?;
            return Ok(Mutation::REFUSED);
        }
        let scope = self.scope_for(&input.profile);
        let c = self.state_mut()?;
        c.bookmarks
            .retain(|o| !(o.scope == scope && o.key == input.key));
        c.bookmarks.push(BookmarkOp {
            scope,
            op: BookmarkOpKind::Remove,
            key: input.key.clone(),
            value: None,
        });
        Ok(Mutation::saved(self.save(true, host)))
    }
}

fn has_bookmark_for(c: &CompanionState, scope: &str, url: &str) -> bool {
    let removing: HashSet<String> = c
        .bookmarks
        .iter()
        .filter(|o| o.scope == scope && o.op == BookmarkOpKind::Remove)
        .map(|o| format!("bm:{}", o.key))
        .collect();
    if c.bookmarks.iter().any(|o| {
        o.scope == scope
            && o.op == BookmarkOpKind::Add
            && o.value.as_ref().and_then(|v| js::as_str(js::field(v, "u"))) == Some(url)
    }) {
        return true;
    }
    let Some(state) = c.scopes.get(scope) else {
        return false;
    };
    visible(state, "bm:").any(|(key, b)| {
        !removing.contains(key)
            && js::as_str(js::field(b, "k")) == Some("u")
            && js::as_str(js::field(b, "u")).is_some_and(|u| from_legacy_url(u) == url)
    })
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SendInput {
    pub profile: String,
    pub key: String,
    pub u: String,
    pub t: String,
    pub to: String,
    pub at: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProfileKey {
    pub profile: String,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RemovalsDone {
    pub profile: String,
    pub urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct BookmarkInput {
    pub profile: String,
    pub key: String,
    pub u: String,
    pub t: String,
    pub at: f64,
}
