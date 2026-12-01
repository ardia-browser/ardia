use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use ardia_state::ProfileId;
use ardia_state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use ardia_state::sync_engine::{IndexMap, IndexSet, js_json};
use serde_json::{Map, Value, json};

use super::{CycleContext, data_engine};

pub const EXTENSION: &str = "ext:";
pub const EXTENSION_APPROVAL: &str = "ext:v:";
pub const MAX_INTENTS_FILE: u64 = 16_000_000;
pub const INTENTS_UNREADABLE: &str = "sync_extension_intents_unreadable";
pub const RETRY_MS: i64 = 3_600_000;
pub const INTENTS_DOC: &str = "sync-extensions.json";
pub const HELD: &str = "held";
pub const HELD_INSTALLS: &str = "sync_extension_held_installs";
pub const HOLD_UNSAVED: &str = "sync_extension_hold_unsaved";

pub fn extension_key(id: &str) -> String {
    format!("{EXTENSION}{id}")
}

pub fn approval_key(id: &str) -> String {
    format!("{EXTENSION_APPROVAL}{id}")
}

fn id_of(key: &str) -> &str {
    key.strip_prefix(EXTENSION_APPROVAL)
        .or_else(|| key.strip_prefix(EXTENSION))
        .unwrap_or(key)
}

fn is_state_key(key: &str) -> bool {
    key.starts_with(EXTENSION) && !key.starts_with(EXTENSION_APPROVAL)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtensionState {
    pub on: bool,
    pub inc: bool,
    pub pin: bool,
}

impl ExtensionState {
    fn to_value(self) -> Value {
        json!({ "on": self.on, "inc": self.inc, "pin": self.pin })
    }
}

fn is_removal(v: Option<&Value>) -> bool {
    v.and_then(|v| v.get("removed")) == Some(&Value::Bool(true))
}

fn extension_state(v: Option<&Value>) -> Option<ExtensionState> {
    if is_removal(v) {
        return None;
    }
    let v = v?.as_object()?;
    Some(ExtensionState {
        on: v.get("on")?.as_bool()?,
        inc: v.get("inc")?.as_bool()?,
        pin: v.get("pin")?.as_bool()?,
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalExtension {
    pub id: String,
    pub syncable: bool,
    pub version: Option<String>,
    pub approved: bool,
    pub fingerprint: Option<String>,
    pub user_disabled: bool,
    pub incognito: bool,
    pub pinned: bool,
}

impl LocalExtension {
    fn state(&self) -> ExtensionState {
        ExtensionState {
            on: !self.user_disabled,
            inc: self.incognito,
            pin: self.pinned,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalExtensions {
    pub ready: bool,
    pub extensions: Vec<LocalExtension>,
    pub pending: Vec<String>,
    pub settling: Vec<String>,
    pub queued: Vec<String>,
    pub intents: Vec<(String, String)>,
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn local_extensions(reply: &Value) -> Option<LocalExtensions> {
    let reply = reply.as_object()?;
    let extensions = reply
        .get("extensions")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|e| {
                    Some(LocalExtension {
                        id: e.get("id")?.as_str()?.to_owned(),
                        syncable: e.get("syncable").and_then(Value::as_bool).unwrap_or(false),
                        version: e.get("version").and_then(Value::as_str).map(str::to_owned),
                        approved: e.get("approved").and_then(Value::as_bool).unwrap_or(false),
                        fingerprint: e
                            .get("fingerprint")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        user_disabled: e
                            .get("userDisabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        incognito: e.get("incognito").and_then(Value::as_bool).unwrap_or(false),
                        pinned: e.get("pinned").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let intents = reply
        .get("intents")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|i| {
                    Some((
                        i.get("id")?.as_str()?.to_owned(),
                        i.get("kind")?.as_str()?.to_owned(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(LocalExtensions {
        ready: reply.get("ready").and_then(Value::as_bool).unwrap_or(false),
        extensions,
        pending: strings(reply.get("pending")),
        settling: strings(reply.get("settling")),
        queued: strings(reply.get("queued")),
        intents,
    })
}

fn same_state(a: ExtensionState, b: ExtensionState) -> bool {
    a == b
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Intent {
    pub kind: String,
    pub g: u64,
}

#[derive(Default)]
pub struct IntentStore {
    loaded: bool,
    path: Option<PathBuf>,
    generation: u64,
    profiles: BTreeMap<String, BTreeMap<String, Intent>>,
    unreadable: Option<String>,
}

impl IntentStore {
    fn load(&mut self, path: Option<PathBuf>) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.path = path;
        let read = match &self.path {
            Some(path) => crate::sync_engine::store::durable::read_capped(path, MAX_INTENTS_FILE),
            None => Ok(None),
        };
        let saved = match read {
            Ok(None) => Value::Null,
            Ok(Some(bytes)) if bytes.iter().all(u8::is_ascii_whitespace) => Value::Null,
            Ok(Some(bytes)) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(saved) => saved,
                Err(problem) => {
                    self.refuse_saves(format!("it isn't a readable document: {problem}"));
                    return;
                }
            },
            Err(problem) => {
                self.refuse_saves(problem.to_string());
                return;
            }
        };
        self.generation = saved
            .get("generation")
            .and_then(Value::as_f64)
            .map_or(0, |g| g.max(0.0) as u64);
        for (profile, intents) in saved
            .get("profiles")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let entries = intents
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(id, i)| {
                    Some((
                        id.clone(),
                        Intent {
                            kind: i.get("kind")?.as_str()?.to_owned(),
                            g: i.get("g")?.as_f64()? as u64,
                        },
                    ))
                })
                .collect();
            self.profiles.insert(profile.clone(), entries);
        }
    }

    fn refuse_saves(&mut self, problem: String) {
        log::warn!(
            "[sync] the extension intents file {} can't be read ({problem}), so it is kept as it is and not written this run",
            self.path
                .as_deref()
                .map_or_else(String::new, |path| path.display().to_string())
        );
        ardia_telemetry::counts::add(INTENTS_UNREADABLE, 1);
        self.unreadable = Some(problem);
    }

    fn save(&self) {
        self.save_within(MAX_INTENTS_FILE);
    }

    fn save_within(&self, cap: u64) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        if self.unreadable.is_some() {
            return false;
        }
        let profiles: Map<String, Value> = self
            .profiles
            .iter()
            .map(|(p, intents)| {
                (
                    p.clone(),
                    Value::Object(
                        intents
                            .iter()
                            .map(|(id, i)| (id.clone(), json!({ "kind": i.kind, "g": i.g })))
                            .collect(),
                    ),
                )
            })
            .collect();
        let text =
            js_json(&json!({ "generation": self.generation, "profiles": profiles, "version": 1 }));
        if text.len() as u64 > cap {
            log::warn!(
                "[sync] the extension intents would be {} bytes, over the {cap} a start reads back, so they aren't written",
                text.len()
            );
            return false;
        }
        let temp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
        if std::fs::write(&temp, text)
            .and_then(|_| std::fs::rename(&temp, path))
            .is_err()
        {
            let _ = std::fs::remove_file(&temp);
            return false;
        }
        true
    }

    fn hold(&mut self, profile: &str, id: &str) -> bool {
        if self.unreadable.is_some() {
            return false;
        }
        if self
            .profiles
            .get(profile)
            .and_then(|by_id| by_id.get(id))
            .is_some_and(|i| i.kind == HELD)
        {
            return true;
        }
        let prev_gen = self.generation;
        self.generation += 1;
        let g = self.generation;
        let prev = self
            .profiles
            .entry(profile.to_owned())
            .or_default()
            .insert(
                id.to_owned(),
                Intent {
                    kind: HELD.to_owned(),
                    g,
                },
            );
        if self.path.is_some() && !self.save_within(MAX_INTENTS_FILE) {
            self.generation = prev_gen;
            if let Some(by_id) = self.profiles.get_mut(profile) {
                if let Some(old) = prev {
                    by_id.insert(id.to_owned(), old);
                } else {
                    by_id.remove(id);
                }
            }
            return false;
        }
        true
    }

    fn release(&mut self, profile: &str, id: &str) {
        let Some(by_id) = self.profiles.get_mut(profile) else {
            return;
        };
        if by_id.get(id).is_some_and(|i| i.kind == HELD) {
            by_id.remove(id);
            self.save();
        }
    }

    pub fn note(&mut self, profile: &str, id: &str, kind: &str) {
        self.generation += 1;
        let g = self.generation;
        self.profiles.entry(profile.to_owned()).or_default().insert(
            id.to_owned(),
            Intent {
                kind: kind.to_owned(),
                g,
            },
        );
        self.save();
    }

    fn of(&self, profile: &str) -> BTreeMap<String, Intent> {
        self.profiles.get(profile).cloned().unwrap_or_default()
    }

    fn settle(&mut self, profile: &str, published: &BTreeMap<String, u64>) {
        let Some(by_id) = self.profiles.get_mut(profile) else {
            return;
        };
        let before = by_id.len();
        by_id.retain(|id, i| published.get(id) != Some(&i.g));
        if by_id.len() != before {
            self.save();
        }
    }
}

#[derive(Default)]
struct Memory {
    tried: HashMap<String, i64>,
    unsettled: HashSet<String>,
}

const INTENTS_SLOT: &str = "extensions:intents";

pub enum Change {
    Install {
        id: String,
        record: ExtensionState,
    },
    Reconcile {
        id: String,
        record: ExtensionState,
    },
    Cancel {
        id: String,
    },
}

impl Change {
    fn id(&self) -> &str {
        match self {
            Change::Install { id, .. } | Change::Reconcile { id, .. } | Change::Cancel { id } => id,
        }
    }

    fn plan(&self) -> Value {
        match self {
            Change::Cancel { id } => json!({ "id": id, "record": { "removed": true } }),
            Change::Install { id, record } | Change::Reconcile { id, record } => {
                json!({ "id": id, "record": record.to_value() })
            }
        }
    }
}

pub struct ExtensionsAdapter {
    cx: CycleContext,
    profile: ProfileId,
    engine_profile: String,
    slot: String,
}

pub fn adapter(cx: &CycleContext, profile: &ProfileId) -> Vec<Box<dyn Adapter>> {
    vec![Box::new(ExtensionsAdapter::new(cx, profile))]
}

impl ExtensionsAdapter {
    fn new(cx: &CycleContext, profile: &ProfileId) -> Self {
        let engine_profile = cx.host.state().engine_profile(profile);
        ExtensionsAdapter {
            cx: cx.clone(),
            profile: profile.clone(),
            engine_profile,
            slot: format!("extensions:{profile}"),
        }
    }

    fn intents_path(&self) -> Option<PathBuf> {
        if !self.cx.host.has_main() {
            return None;
        }
        self.cx
            .host
            .on_main(Duration::from_secs(5), |c| c.data_dir())
            .flatten()
            .map(|d| d.join(INTENTS_DOC))
    }

    fn with_intents<T>(&self, f: impl FnOnce(&mut IntentStore) -> T) -> T {
        let path = {
            let mut memory = self.cx.memory.lock();
            let loaded = memory.slot::<IntentStore>(INTENTS_SLOT).loaded;
            drop(memory);
            if loaded {
                None
            } else {
                Some(self.intents_path())
            }
        };
        let mut memory = self.cx.memory.lock();
        let store = memory.slot::<IntentStore>(INTENTS_SLOT);
        if let Some(path) = path {
            store.load(path);
        }
        f(store)
    }

    fn with_memory<T>(&self, f: impl FnOnce(&mut Memory) -> T) -> T {
        f(self.cx.memory.lock().slot::<Memory>(&self.slot))
    }

    fn read(&self) -> Option<LocalExtensions> {
        let reply = data_engine::call(
            &self.cx,
            &self.profile,
            "ac_extensions_sync_state",
            json!({}),
        )?;
        let local = local_extensions(&reply)?;
        if !local.intents.is_empty() {
            let profile = self.engine_profile.clone();
            self.with_intents(|store| {
                for (id, kind) in &local.intents {
                    store.note(&profile, id, kind);
                }
            });
        }
        Some(local)
    }

    fn intents(&self) -> BTreeMap<String, Intent> {
        let profile = self.engine_profile.clone();
        self.with_intents(|store| store.of(&profile))
    }

    fn run(&self, change: Change) -> bool {
        let ok = data_engine::call(
            &self.cx,
            &self.profile,
            "ac_extensions_sync_apply",
            change.plan(),
        )
        .is_some();
        let id = change.id().to_owned();
        self.with_memory(|m| {
            if ok {
                m.unsettled.remove(&id);
            } else {
                m.unsettled.insert(id);
            }
        });
        ok
    }

    fn reconcile_one(
        &self,
        id: &str,
        record: Option<&Value>,
        local: &LocalExtensions,
        intents: &BTreeMap<String, Intent>,
        joined: bool,
        held: &dyn Fn() -> bool,
    ) -> bool {
        if held() {
            return false;
        }
        let e = local.extensions.iter().find(|x| x.id == id);
        let pending = local.pending.iter().any(|p| p == id);
        let queued = local.queued.iter().any(|p| p == id);
        let held_here = intents.get(id).is_some_and(|i| i.kind == HELD);
        if is_removal(record) {
            if intents.get(id).is_some_and(|i| i.kind == "installed") {
                return true;
            }
            if e.is_none() && (pending || queued) {
                return self.run(Change::Cancel { id: id.to_owned() });
            }
            if !held_here && !joined && e.is_some_and(|e| e.syncable) {
                let profile = self.engine_profile.clone();
                self.with_intents(|store| store.note(&profile, id, "installed"));
            }
            return true;
        }
        let Some(record) = extension_state(record) else {
            return true;
        };
        if let Some(e) = e {
            if !e.syncable {
                return true;
            }
            let wanted = if held_here || !joined {
                never_turned_on(record, e.state())
            } else {
                record
            };
            if !same_state(wanted, e.state()) {
                return self.run(Change::Reconcile {
                    id: id.to_owned(),
                    record: wanted,
                });
            }
            return true;
        }
        if intents.get(id).is_some_and(|i| i.kind == "uninstalled") {
            return true;
        }
        let profile = self.engine_profile.clone();
        if !self.with_intents(|store| store.hold(&profile, id)) {
            ardia_telemetry::counts::add(HOLD_UNSAVED, 1);
            return false;
        }
        if !held_here {
            ardia_telemetry::counts::add(HELD_INSTALLS, 1);
        }
        self.run(Change::Install {
            id: id.to_owned(),
            record: arrives_off(record),
        })
    }
}

fn arrives_off(record: ExtensionState) -> ExtensionState {
    ExtensionState {
        on: false,
        inc: false,
        pin: record.pin,
    }
}

fn never_turned_on(record: ExtensionState, here: ExtensionState) -> ExtensionState {
    ExtensionState {
        on: record.on && here.on,
        inc: record.inc && here.inc,
        pin: record.pin,
    }
}

impl Adapter for ExtensionsAdapter {
    fn prefix(&self) -> &str {
        EXTENSION
    }

    fn adopt_remote_on_join(&self) -> bool {
        true
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let local = self.read().filter(|l| l.ready)?;
        let intents = self.intents();
        let unsettled = self.with_memory(|m| m.unsettled.clone());
        let mut values = IndexMap::new();
        let mut captured: BTreeMap<String, u64> = BTreeMap::new();
        let mut installed = HashSet::new();
        let settling: HashSet<&String> = local
            .pending
            .iter()
            .chain(local.settling.iter())
            .chain(unsettled.iter())
            .collect();
        for e in &local.extensions {
            if !e.syncable || e.version.as_deref().is_none_or(str::is_empty) {
                continue;
            }
            installed.insert(e.id.clone());
            if settling.contains(&e.id) {
                continue;
            }
            if intents.get(&e.id).is_some_and(|i| i.kind == HELD) {
                if !e.state().on {
                    continue;
                }
                let profile = self.engine_profile.clone();
                self.with_intents(|store| store.release(&profile, &e.id));
            }
            let key = extension_key(&e.id);
            let stored = cx.base(&key);
            let explicit = intents.get(&e.id).is_some_and(|i| i.kind == "installed");
            if !explicit && ((cx.known(&key) && stored.is_none()) || is_removal(stored.as_ref())) {
                continue;
            }
            values.insert(key, e.state().to_value());
            if explicit {
                captured.insert(e.id.clone(), intents[&e.id].g);
            }
        }
        for (id, intent) in &intents {
            if intent.kind != "uninstalled" || installed.contains(id) {
                continue;
            }
            values.insert(extension_key(id), json!({ "removed": true }));
            captured.insert(id.clone(), intent.g);
        }
        let mine: HashSet<String> = values.keys().cloned().collect();
        let republish_ids: HashSet<String> = captured
            .keys()
            .filter(|id| !cx.queued(&extension_key(id)))
            .cloned()
            .collect();
        let memory = self.cx.memory.clone();
        let profile = self.engine_profile.clone();
        Some(
            Extraction::of(values)
                .ignoring(move |key| !mine.contains(key))
                .republishing(move |key| is_state_key(key) && republish_ids.contains(id_of(key)))
                .on_published(move |keys| {
                    let settled: BTreeMap<String, u64> = keys
                        .iter()
                        .filter(|k| is_state_key(k))
                        .map(|k| id_of(k).to_owned())
                        .filter_map(|id| captured.get(&id).map(|g| (id, *g)))
                        .collect();
                    if !settled.is_empty() {
                        memory
                            .lock()
                            .slot::<IntentStore>(INTENTS_SLOT)
                            .settle(&profile, &settled);
                    }
                }),
        )
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let Some(local) = self.read().filter(|l| l.ready) else {
            return false;
        };
        let intents = self.intents();
        let held = || records.held();
        let ids: IndexSet<String> = changed.iter().map(|k| id_of(k).to_owned()).collect();
        let mut ok = true;
        for id in ids {
            ok = self.reconcile_one(
                &id,
                visible.get(&extension_key(&id)),
                &local,
                &intents,
                records.joined,
                &held,
            ) && ok;
        }
        ok && !records.held()
    }
}

pub fn reconcile(cx: &CycleContext, profile: &ProfileId, visible: &IndexMap<String, Value>) {
    let adapter = ExtensionsAdapter::new(cx, profile);
    let Some(local) = adapter.read().filter(|l| l.ready) else {
        return;
    };
    let intents = adapter.intents();
    let now = ardia_state::store::now_ms();
    let held = || cx.host.quitting();
    for (key, record) in visible {
        if !is_state_key(key) || extension_state(Some(record)).is_none() {
            continue;
        }
        let id = id_of(key).to_owned();
        if local.extensions.iter().any(|x| x.id == id) {
            continue;
        }
        if held() {
            return;
        }
        let recent = adapter.with_memory(|m| m.tried.get(&id).is_some_and(|t| now - t < RETRY_MS));
        if local.pending.contains(&id) || recent {
            continue;
        }
        adapter.with_memory(|m| m.tried.insert(id.clone(), now));
        adapter.reconcile_one(&id, Some(record), &local, &intents, true, &held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync_engine::adapters::data_engine::fake;
    use crate::sync_engine::adapters::tests_support::{MemoryTransport, run_cycle};
    use ardia_state::BrowserState;
    use ardia_state::sync_engine::scope::{ScopeOptions, ScopeState, compact};
    use parking_lot::Mutex;
    use std::sync::Arc;

    type Installed = Arc<Mutex<Vec<Value>>>;
    type Applied = Arc<Mutex<Vec<Value>>>;

    fn serve(engine: &fake::FakeEngine, installed: Installed, applied: Applied) {
        engine.answer(move |name, args| match name {
            "ac_extensions_sync_state" => Some(json!({ "ready": true, "extensions": installed.lock().clone(), "pending": [] })),
            "ac_extensions_sync_apply" => {
                applied.lock().push(args.clone());
                let id = args["id"].as_str()?.to_owned();
                let record = &args["record"];
                if record.get("removed").is_none() {
                    let mut list = installed.lock();
                    list.retain(|e| e["id"] != id);
                    list.push(json!({ "id": id, "syncable": true, "version": "1.0", "approved": true, "fingerprint": "fp", "userDisabled": !record["on"].as_bool().unwrap_or(true), "incognito": record["inc"], "pinned": record["pin"] }));
                }
                Some(json!({ "ok": true }))
            }
            _ => None,
        });
    }

    fn mac(name: &str, installed: Vec<Value>) -> (CycleContext, Installed, Applied) {
        let (cx, engine) = fake::context(BrowserState::default(), name);
        let list: Installed = Arc::new(Mutex::new(installed));
        let applied: Applied = Arc::new(Mutex::new(Vec::new()));
        serve(&engine, list.clone(), applied.clone());
        (cx, list, applied)
    }

    fn joined() -> ScopeState {
        ScopeState {
            joined: true,
            ..ScopeState::default()
        }
    }

    fn joining() -> ScopeState {
        ScopeState {
            await_remote: Some(true),
            ..ScopeState::default()
        }
    }

    fn intent(cx: &CycleContext, id: &str) -> Option<String> {
        cx.memory
            .lock()
            .slot::<IntentStore>(INTENTS_SLOT)
            .of("")
            .get(id)
            .map(|i| i.kind.clone())
    }

    fn installed_on(e: &Value) -> bool {
        !e["userDisabled"].as_bool().unwrap_or(false)
    }

    #[test]
    fn an_extension_installed_on_one_mac_arrives_turned_off_on_the_other_and_a_removal_is_a_live_record() {
        let transport = MemoryTransport::default();
        let profile = ProfileId::default_profile();
        let (a, ia, _) = mac(
            "AAAA",
            vec![
                json!({ "id": "abc", "syncable": true, "version": "1.0", "approved": true, "fingerprint": "fp", "pinned": true }),
            ],
        );
        let (b, ib, applied_b) = mac("BBBB", Vec::new());
        let (mut sa, mut sb) = (joined(), joined());
        run_cycle(&transport, "p:x", &mut sa, "AAAA", adapter(&a, &profile));
        assert_eq!(
            sa.records["ext:abc"].v,
            json!({ "on": true, "inc": false, "pin": true })
        );
        assert!(!sa.records.contains_key("ext:v:abc"), "no approval is published");
        run_cycle(&transport, "p:x", &mut sb, "BBBB", adapter(&b, &profile));
        assert_eq!(
            applied_b.lock()[0],
            json!({ "id": "abc", "record": { "on": false, "inc": false, "pin": true } })
        );
        assert_eq!(intent(&b, "abc").as_deref(), Some(HELD));
        run_cycle(&transport, "p:x", &mut sb, "BBBB", adapter(&b, &profile));
        assert_eq!(
            sb.records["ext:abc"].v,
            json!({ "on": true, "inc": false, "pin": true }),
            "the held copy's off state is never published over the record"
        );
        ib.lock()[0]["userDisabled"] = json!(false);
        run_cycle(&transport, "p:x", &mut sb, "BBBB", adapter(&b, &profile));
        assert_eq!(intent(&b, "abc"), None, "turning it on here ends the hold");
        ia.lock()[0]["userDisabled"] = json!(true);
        run_cycle(&transport, "p:x", &mut sa, "AAAA", adapter(&a, &profile));
        run_cycle(&transport, "p:x", &mut sb, "BBBB", adapter(&b, &profile));
        assert!(!installed_on(&ib.lock()[0]), "once confirmed here, its state follows");
        ia.lock()[0]["userDisabled"] = json!(false);
        run_cycle(&transport, "p:x", &mut sa, "AAAA", adapter(&a, &profile));
        run_cycle(&transport, "p:x", &mut sb, "BBBB", adapter(&b, &profile));
        assert!(installed_on(&ib.lock()[0]));
        ia.lock().clear();
        a.memory
            .lock()
            .slot::<IntentStore>(INTENTS_SLOT)
            .note("", "abc", "uninstalled");
        run_cycle(&transport, "p:x", &mut sa, "AAAA", adapter(&a, &profile));
        assert_eq!(sa.records["ext:abc"].v, json!({ "removed": true }));
        let applied = applied_b.lock().len();
        run_cycle(&transport, "p:x", &mut sb, "BBBB", adapter(&b, &profile));
        assert_eq!(ib.lock().len(), 1, "sync never uninstalls");
        assert_eq!(applied_b.lock().len(), applied);
    }

    #[test]
    fn an_older_snapshot_served_to_a_joining_mac_never_turns_a_removed_extension_on() {
        let transport = MemoryTransport::default();
        let profile = ProfileId::default_profile();
        let (a, ia, _) = mac(
            "AAAA",
            vec![
                json!({ "id": "abc", "syncable": true, "version": "1.0", "approved": true, "fingerprint": "fp", "incognito": true }),
            ],
        );
        let mut sa = joined();
        run_cycle(&transport, "p:x", &mut sa, "AAAA", adapter(&a, &profile));
        transport.inject(
            "p:x",
            "OLD0",
            vec![("ext:v:abc", json!({ "v": "1.0", "fps": ["fp"] }))],
        );
        run_cycle(&transport, "p:x", &mut sa, "AAAA", adapter(&a, &profile));
        assert!(
            compact(
                &mut sa,
                &transport,
                "p:x",
                "AAAA",
                ardia_state::store::now_ms(),
                &mut ScopeOptions::default(),
                true
            )
            .unwrap()
        );
        let replayed = transport.copy();
        ia.lock().clear();
        a.memory
            .lock()
            .slot::<IntentStore>(INTENTS_SLOT)
            .note("", "abc", "uninstalled");
        run_cycle(&transport, "p:x", &mut sa, "AAAA", adapter(&a, &profile));
        assert_eq!(sa.records["ext:abc"].v, json!({ "removed": true }));

        let (b, ib, applied_b) = mac("BBBB", Vec::new());
        let mut sb = joining();
        for _ in 0..3 {
            run_cycle(&replayed, "p:x", &mut sb, "BBBB", adapter(&b, &profile));
            reconcile(&b, &profile, &sb.visible(EXTENSION));
        }
        let applied = applied_b.lock().clone();
        assert_eq!(
            applied,
            vec![json!({ "id": "abc", "record": { "on": false, "inc": false, "pin": false } })],
            "it arrives turned off, out of private windows and with no grant"
        );
        assert!(!installed_on(&ib.lock()[0]));
        assert!(
            replayed
                .all_ops()
                .iter()
                .filter(|(k, _)| k == "ext:abc")
                .all(|(_, v)| v == &json!({ "on": true, "inc": true, "pin": false })),
            "nothing of the held copy is published"
        );
    }

    #[test]
    fn a_joining_mac_never_turns_on_an_extension_it_has_turned_off() {
        let transport = MemoryTransport::default();
        let profile = ProfileId::default_profile();
        let (a, _, _) = mac(
            "AAAA",
            vec![
                json!({ "id": "abc", "syncable": true, "version": "1.0", "approved": true, "fingerprint": "fp", "incognito": true }),
            ],
        );
        let mut sa = joined();
        run_cycle(&transport, "p:x", &mut sa, "AAAA", adapter(&a, &profile));
        let (b, ib, applied_b) = mac(
            "BBBB",
            vec![
                json!({ "id": "abc", "syncable": true, "version": "1.0", "approved": false, "fingerprint": "fp", "userDisabled": true, "pinned": false }),
            ],
        );
        let mut sb = joining();
        run_cycle(&transport, "p:x", &mut sb, "BBBB", adapter(&b, &profile));
        reconcile(&b, &profile, &sb.visible(EXTENSION));
        assert!(applied_b.lock().is_empty(), "{:?}", applied_b.lock());
        assert!(!installed_on(&ib.lock()[0]));
    }

    #[test]
    fn an_intents_file_that_cant_be_read_is_kept_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sync-extension-intents.json");
        std::fs::File::create(&path)
            .unwrap()
            .set_len(1 << 40)
            .unwrap();
        let mut store = IntentStore::default();
        store.load(Some(path.clone()));
        store.note("p1", "abc", "install");
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 1 << 40);
        assert!(store.unreadable.is_some());
        std::fs::write(&path, b"{not json").unwrap();
        let mut store = IntentStore::default();
        store.load(Some(path.clone()));
        store.note("p1", "abc", "install");
        assert_eq!(std::fs::read(&path).unwrap(), b"{not json");
        assert_eq!(store.of("p1").len(), 1, "the intent still counts in memory");
    }

    #[test]
    fn an_intents_document_over_its_cap_is_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sync-extension-intents.json");
        let mut store = IntentStore::default();
        store.load(Some(path.clone()));
        store.note("p1", "abc", "install");
        let saved = std::fs::read(&path).unwrap();
        store.generation += 1;
        store.profiles.entry("p1".into()).or_default().insert(
            "def".into(),
            Intent {
                kind: "install".into(),
                g: store.generation,
            },
        );
        assert!(!store.save_within(16));
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        assert!(store.save_within(MAX_INTENTS_FILE));
        assert_ne!(std::fs::read(&path).unwrap(), saved);
    }

    #[test]
    fn a_failed_hold_save_does_not_stick_in_memory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sync-extension-intents.json");
        std::fs::write(&path, b"{not json").unwrap();
        let mut store = IntentStore::default();
        store.load(Some(path.clone()));
        assert!(!store.hold("p1", "abc"));
        assert!(!store.hold("p1", "abc"));
        assert!(!store.of("p1").contains_key("abc"));
        let missing_parent = dir.path().join("no-such-dir").join("intents.json");
        let mut store = IntentStore::default();
        store.load(Some(missing_parent));
        assert!(!store.hold("p1", "abc"));
        assert!(!store.hold("p1", "abc"));
        assert!(!store.of("p1").contains_key("abc"));
    }
}
