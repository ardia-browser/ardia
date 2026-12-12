use crate::cancel::{CancelToken, CycleTicket};
use crate::companion::adapters::{LocalTab, LocalVisit};
use crate::companion::cycle::Mutation;
use crate::companion::{
    BookmarkInput, Companion, CompanionError, CycleInput, LoadInput, LoginInput, ProfileKey,
    RemovalsDone, SendInput, SendState, View,
};
use crate::error::SyncError;
use crate::folder::{FolderError, SyncFolder};
use crate::host::{ChainStatus, Host};
use crate::keys::{LOCAL_SCOPE_TAG, SyncKeys, is_tag};
use crate::store::{LocalFile, LocalStore};
use crate::vault::{Limits, Vault, VaultError};
use ardia_sync_merge::{IndexMap, Listing, Millis, TransportError, now_ms};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;
use zeroize::Zeroizing;

pub type NowSource = Arc<dyn Fn() -> Millis + Send + Sync>;
pub type IdSource = Arc<dyn Fn() -> Result<String, SyncError> + Send + Sync>;

#[derive(Clone)]
pub struct EngineOptions {
    pub limits: Limits,
    pub chain_seen: bool,
    pub now: NowSource,
    pub file_ids: IdSource,
}

impl Default for EngineOptions {
    fn default() -> Self {
        EngineOptions {
            limits: Limits::default(),
            chain_seen: false,
            now: Arc::new(now_ms),
            file_ids: Arc::new(crate::keys::new_device_id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub scope: String,
    pub seq: u64,
    pub batch: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncJournal {
    pub entries: Vec<JournalEntry>,
}

#[derive(Deserialize)]
struct Sequence {
    seq: u64,
}

#[derive(Deserialize)]
struct Origin {
    device: String,
}

impl SyncJournal {
    fn add(&mut self, scope: &str, batches: &[String]) -> Result<(), TransportError> {
        for batch in batches {
            let seq = serde_json::from_str::<Sequence>(batch)
                .map_err(|_| TransportError::Failed("couldn't save the sync journal".into()))?
                .seq;
            if self
                .entries
                .iter()
                .any(|e| e.scope == scope && e.seq == seq)
            {
                continue;
            }
            self.entries.push(JournalEntry {
                scope: scope.to_owned(),
                seq,
                batch: batch.clone(),
            });
        }
        Ok(())
    }

    fn prune(&mut self, saved: &BTreeMap<String, u64>) {
        self.entries
            .retain(|e| e.seq > saved.get(&e.scope).copied().unwrap_or(0));
    }

    fn only(self, device: &str) -> SyncJournal {
        SyncJournal {
            entries: self
                .entries
                .into_iter()
                .filter(|e| {
                    serde_json::from_str::<Origin>(&e.batch).is_ok_and(|o| o.device == device)
                })
                .collect(),
        }
    }

    fn batches(&self) -> IndexMap<String, Value> {
        let mut scopes: BTreeMap<&str, Vec<&JournalEntry>> = BTreeMap::new();
        for entry in &self.entries {
            scopes.entry(&entry.scope).or_default().push(entry);
        }
        scopes
            .into_iter()
            .map(|(scope, mut entries)| {
                entries.sort_by_key(|e| e.seq);
                let parsed = entries
                    .into_iter()
                    .filter_map(|e| serde_json::from_str::<Value>(&e.batch).ok())
                    .collect();
                (scope.to_owned(), Value::Array(parsed))
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreshMarker {
    pub device: String,
    pub ghosts: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderCheck {
    Matches,
    Mismatch,
    NoSyncData,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalTabRecord {
    pub url: String,
    pub title: String,
    pub last_active_ms: i64,
    pub profile_sync_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalVisitRecord {
    pub url: String,
    pub title: String,
    pub visited_at_ms: Vec<i64>,
    pub profile_sync_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalBrowsing {
    pub device_name: String,
    pub tabs: Option<Vec<LocalTabRecord>>,
    pub visits: Option<Vec<LocalVisitRecord>>,
    pub fetched_due: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(flatten)]
    pub view: View,
    #[serde(rename = "syncedAt", default)]
    pub synced_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CachedSnapshot {
    Missing,
    Read(Box<Snapshot>),
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedTab {
    pub key: String,
    pub url: String,
    pub title: String,
    pub from_device: String,
    pub from_device_id: String,
    pub sent_at_ms: i64,
    pub profile_sync_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRemoval {
    pub profile_sync_id: Option<String>,
    pub urls: Vec<String>,
    pub includes_unassigned: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CycleOutcome {
    pub status: ChainStatus,
    pub snapshot: Option<Snapshot>,
    pub received: Vec<ReceivedTab>,
    pub history_removed: Vec<HistoryRemoval>,
    pub visits_due: Vec<String>,
    pub pending: u64,
    pub published: u64,
    pub changed: u64,
    pub chain_seen: bool,
}

impl CycleOutcome {
    fn offline(chain_seen: bool) -> CycleOutcome {
        CycleOutcome {
            status: ChainStatus::Unavailable,
            snapshot: None,
            received: Vec::new(),
            history_removed: Vec::new(),
            visits_due: Vec::new(),
            pending: 0,
            published: 0,
            changed: 0,
            chain_seen,
        }
    }
}

enum SealedRead {
    Missing,
    Opened(Zeroizing<Vec<u8>>),
    Unreadable,
    Failed,
}

static LIVE: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static TOKENS: AtomicU64 = AtomicU64::new(1);

fn read_sealed(store: &dyn LocalStore, keys: &SyncKeys, file: LocalFile) -> SealedRead {
    match store.read(file) {
        Err(_) => SealedRead::Failed,
        Ok(None) => SealedRead::Missing,
        Ok(Some(bytes)) => keys
            .open(&bytes, LOCAL_SCOPE_TAG, file.seal_id())
            .map_or(SealedRead::Unreadable, SealedRead::Opened),
    }
}

fn write_sealed(
    store: &dyn LocalStore,
    keys: &SyncKeys,
    file: LocalFile,
    payload: &[u8],
) -> Result<(), SyncError> {
    let sealed = keys.seal(payload, LOCAL_SCOPE_TAG, file.seal_id())?;
    Ok(store.write(file, &sealed)?)
}

fn read_fresh(store: &dyn LocalStore) -> Option<FreshMarker> {
    store
        .read(LocalFile::Fresh)
        .ok()
        .flatten()
        .and_then(|b| serde_json::from_slice(&b).ok())
}

struct EngineHost<'a> {
    vault: Vault<'a>,
    store: &'a dyn LocalStore,
    keys: &'a SyncKeys,
    device: &'a str,
    journal: &'a RefCell<SyncJournal>,
    chain_seen: &'a Cell<bool>,
    timed_out: Cell<bool>,
    file_ids: &'a IdSource,
}

impl EngineHost<'_> {
    fn timed_out<T>(&self) -> Result<T, TransportError> {
        self.timed_out.set(true);
        Err(TransportError::Unreadable(
            "the sync folder didn't answer in time".into(),
        ))
    }
}

impl Host for EngineHost<'_> {
    fn chain_status(&self) -> ChainStatus {
        let Ok(entries) = self.vault.folder.list("") else {
            self.timed_out.set(true);
            return ChainStatus::Unavailable;
        };
        if entries.iter().any(|e| e.name == self.keys.chain_tag()) {
            self.chain_seen.set(true);
            return ChainStatus::Ok;
        }
        if self.chain_seen.get() || entries.iter().any(|e| e.name != ".DS_Store") {
            ChainStatus::Missing
        } else {
            ChainStatus::Unavailable
        }
    }

    fn read(&self, scope: &str, known: &[String]) -> Result<Listing, TransportError> {
        match self.vault.read(scope, known) {
            Ok(listing) if listing.timed_out => self.timed_out(),
            Ok(listing) => Ok(listing.listing),
            Err(FolderError::TimedOut) => self.timed_out(),
            Err(e) => Err(TransportError::Unreadable(e.to_string())),
        }
    }

    fn write(&self, scope: &str, payload: &str) -> Result<String, TransportError> {
        let id = (self.file_ids)().map_err(|e| TransportError::Failed(e.to_string()))?;
        match self.vault.write(scope, payload.as_bytes(), &id) {
            Ok(()) => Ok(id),
            Err(VaultError::ChainMissing) => Err(TransportError::ChainMissing),
            Err(VaultError::Cancelled | VaultError::Folder(FolderError::TimedOut)) => {
                self.timed_out()
            }
            Err(e) => Err(TransportError::Failed(e.to_string())),
        }
    }

    fn remove(&self, scope: &str, ids: &[String]) -> Result<(), TransportError> {
        self.vault
            .remove(scope, ids)
            .map_err(|e| TransportError::Failed(e.to_string()))
    }

    fn persist_journal(&self, scope: &str, batches: &[String]) -> Result<(), TransportError> {
        let mut next = self.journal.borrow().clone();
        next.add(scope, batches)?;
        let json = serde_json::to_vec(&next)
            .map_err(|_| TransportError::Failed("couldn't save the sync journal".into()))?;
        write_sealed(self.store, self.keys, LocalFile::Journal, &json)
            .map_err(|_| TransportError::Failed("couldn't save the sync journal".into()))?;
        *self.journal.borrow_mut() = next;
        Ok(())
    }

    fn save_state(&self, json: &str, seqs: &BTreeMap<String, u64>) -> bool {
        if write_sealed(self.store, self.keys, LocalFile::State, json.as_bytes()).is_err() {
            return false;
        }
        if read_fresh(self.store).is_some_and(|f| f.device == self.device) {
            self.store.remove(LocalFile::Fresh).ok();
        }
        let mut next = self.journal.borrow().clone();
        next.prune(seqs);
        if next != *self.journal.borrow() {
            if next.entries.is_empty() {
                self.store.remove(LocalFile::Journal).ok();
            } else if let Ok(bytes) = serde_json::to_vec(&next) {
                write_sealed(self.store, self.keys, LocalFile::Journal, &bytes).ok();
            }
            *self.journal.borrow_mut() = next;
        }
        true
    }
}

pub struct SyncEngine {
    device: String,
    keys: SyncKeys,
    folder: Arc<dyn SyncFolder>,
    folder_identity: String,
    store: Arc<dyn LocalStore>,
    companion: Companion,
    journal: RefCell<SyncJournal>,
    chain_seen: Cell<bool>,
    loaded: bool,
    retired: bool,
    cancel: CancelToken,
    options: EngineOptions,
    token: u64,
}

impl std::fmt::Debug for SyncEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncEngine")
            .field("device", &self.device)
            .field("loaded", &self.loaded)
            .field("retired", &self.retired)
            .finish_non_exhaustive()
    }
}

impl Drop for SyncEngine {
    fn drop(&mut self) {
        self.release();
    }
}

fn mutated(result: Result<Mutation, CompanionError>) -> Result<Mutation, SyncError> {
    let mutation = result.map_err(|e| SyncError::Sync(e.to_string()))?;
    if mutation.refused == Some(true) {
        return Err(SyncError::Refused);
    }
    if !mutation.saved {
        return Err(SyncError::CouldNotSave);
    }
    Ok(mutation)
}

fn saved(result: Result<crate::companion::Saved, CompanionError>) -> Result<(), SyncError> {
    if result.map_err(|e| SyncError::Sync(e.to_string()))?.saved {
        Ok(())
    } else {
        Err(SyncError::CouldNotSave)
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "millisecond times are far below 2^53"
)]
fn float(ms: i64) -> f64 {
    ms as f64
}

impl SyncEngine {
    pub fn new(
        device_id: &str,
        entropy: &[u8],
        folder: Arc<dyn SyncFolder>,
        folder_identity: &str,
        store: Arc<dyn LocalStore>,
        options: EngineOptions,
    ) -> Result<SyncEngine, SyncError> {
        let keys = SyncKeys::from_entropy(entropy)?;
        let token = TOKENS.fetch_add(1, Ordering::Relaxed);
        {
            let mut live = LIVE.lock();
            if live.contains_key(device_id) {
                return Err(SyncError::EngineAlreadyRunning);
            }
            live.insert(device_id.to_owned(), token);
        }
        Ok(SyncEngine {
            device: device_id.to_owned(),
            keys,
            folder,
            folder_identity: folder_identity.to_owned(),
            store,
            companion: Companion::new(),
            journal: RefCell::new(SyncJournal::default()),
            chain_seen: Cell::new(options.chain_seen),
            loaded: false,
            retired: false,
            cancel: CancelToken::new(),
            options,
            token,
        })
    }

    pub fn prepare_fresh(
        store: &dyn LocalStore,
        device_id: &str,
        ghosts: &[String],
    ) -> Result<(), SyncError> {
        let marker = FreshMarker {
            device: device_id.to_owned(),
            ghosts: ghosts.iter().filter(|g| *g != device_id).cloned().collect(),
        };
        let bytes = serde_json::to_vec(&marker).map_err(|e| SyncError::Sync(e.to_string()))?;
        Ok(store.write(LocalFile::Fresh, &bytes)?)
    }

    pub fn check(entropy: &[u8], folder: &dyn SyncFolder) -> FolderCheck {
        let Ok(keys) = SyncKeys::from_entropy(entropy) else {
            return FolderCheck::Unavailable;
        };
        let Ok(entries) = folder.list("") else {
            return FolderCheck::Unavailable;
        };
        if entries.iter().any(|e| e.name == keys.chain_tag()) {
            FolderCheck::Matches
        } else if entries.iter().any(|e| e.directory && is_tag(&e.name)) {
            FolderCheck::Mismatch
        } else {
            FolderCheck::NoSyncData
        }
    }

    pub fn device_id(&self) -> &str {
        &self.device
    }

    pub fn chain_seen(&self) -> bool {
        self.chain_seen.get()
    }

    pub fn cancel_token(&self) -> CancelToken {
        self.cancel.clone()
    }

    fn release(&self) {
        let mut live = LIVE.lock();
        if live.get(&self.device) == Some(&self.token) {
            live.remove(&self.device);
        }
    }

    fn check_live(&self) -> Result<(), SyncError> {
        if self.retired {
            Err(SyncError::Retired)
        } else {
            Ok(())
        }
    }

    fn now(&self) -> Millis {
        (self.options.now)()
    }

    fn with_host<T>(
        &mut self,
        body: impl FnOnce(&mut Companion, &EngineHost, Millis) -> T,
    ) -> (T, bool) {
        let now = self.now();
        let host = EngineHost {
            vault: Vault {
                folder: self.folder.as_ref(),
                keys: &self.keys,
                cancel: &self.cancel,
                limits: self.options.limits,
                now,
            },
            store: self.store.as_ref(),
            keys: &self.keys,
            device: &self.device,
            journal: &self.journal,
            chain_seen: &self.chain_seen,
            timed_out: Cell::new(false),
            file_ids: &self.options.file_ids,
        };
        let out = body(&mut self.companion, &host, now);
        (out, host.timed_out.get())
    }

    fn read_with_retry(&self, file: LocalFile) -> SealedRead {
        match read_sealed(self.store.as_ref(), &self.keys, file) {
            SealedRead::Failed => read_sealed(self.store.as_ref(), &self.keys, file),
            other => other,
        }
    }

    fn set_aside_files(&self, reason: &str, state: bool, journal: bool) {
        if state {
            self.store.set_aside(LocalFile::State, reason).ok();
        }
        if journal {
            self.store.set_aside(LocalFile::Journal, reason).ok();
        }
        self.store.remove(LocalFile::Snapshot).ok();
    }

    fn load(&mut self) -> Result<(), SyncError> {
        if self.loaded {
            return Ok(());
        }
        let marker = read_fresh(self.store.as_ref());
        let fresh = marker.as_ref().is_some_and(|m| m.device == self.device);
        let mut state: Option<Value> = None;
        match self.read_with_retry(LocalFile::State) {
            SealedRead::Failed => return Err(SyncError::StateUnavailable),
            SealedRead::Unreadable | SealedRead::Missing if !fresh => {
                return Err(SyncError::StateUnreadable);
            }
            SealedRead::Unreadable => self.set_aside_files("previous", true, false),
            SealedRead::Missing => {}
            SealedRead::Opened(data) => {
                let owner = serde_json::from_slice::<Origin>(&data)
                    .ok()
                    .map(|o| o.device);
                if owner.as_deref() == Some(self.device.as_str()) {
                    state = Some(
                        serde_json::from_slice(&data).map_err(|_| SyncError::StateUnreadable)?,
                    );
                } else if fresh {
                    self.set_aside_files("previous", true, false);
                } else {
                    return Err(SyncError::StateUnreadable);
                }
            }
        }
        let journal = match self.read_with_retry(LocalFile::Journal) {
            SealedRead::Failed => return Err(SyncError::StateUnavailable),
            SealedRead::Unreadable if !fresh => return Err(SyncError::StateUnreadable),
            SealedRead::Unreadable => {
                self.set_aside_files("previous", false, true);
                SyncJournal::default()
            }
            SealedRead::Missing => SyncJournal::default(),
            SealedRead::Opened(data) => serde_json::from_slice::<SyncJournal>(&data)
                .map_err(|_| SyncError::StateUnreadable)?
                .only(&self.device),
        };
        let ghosts = if fresh && state.is_none() {
            marker.map_or_default(|m| m.ghosts)
        } else {
            Vec::new()
        };
        let input = LoadInput {
            device: self.device.clone(),
            folder: Some(self.folder_identity.clone()),
            fresh: state.is_none(),
            state,
            journal: Some(journal.batches()),
            ghosts,
        };
        *self.journal.borrow_mut() = journal;
        let (result, _) = self.with_host(|companion, host, now| companion.load(input, host, now));
        match result {
            Ok(loaded) if loaded.saved => {
                self.loaded = true;
                Ok(())
            }
            Ok(_) => Err(SyncError::StateUnavailable),
            Err(_) => Err(SyncError::StateUnreadable),
        }
    }

    pub fn cycle(
        &mut self,
        local: &LocalBrowsing,
        retiring: bool,
        deadline: Option<Instant>,
    ) -> Result<CycleOutcome, SyncError> {
        let ticket = self.cancel.ticket();
        self.cycle_since(ticket, local, retiring, deadline)
    }

    pub fn cycle_since(
        &mut self,
        ticket: CycleTicket,
        local: &LocalBrowsing,
        retiring: bool,
        deadline: Option<Instant>,
    ) -> Result<CycleOutcome, SyncError> {
        self.check_live()?;
        self.cancel.begin(ticket, deadline);
        if self.cancel.is_requested() {
            return Err(SyncError::Cancelled);
        }
        self.load()?;
        let input = CycleInput {
            name: local.device_name.clone(),
            now: None,
            retiring,
            tabs: local.tabs.as_ref().map(|tabs| {
                tabs.iter()
                    .map(|t| LocalTab {
                        u: t.url.clone(),
                        t: t.title.clone(),
                        at: float(t.last_active_ms),
                        p: t.profile_sync_id.clone(),
                    })
                    .collect()
            }),
            visits: local.visits.as_ref().map(|visits| {
                visits
                    .iter()
                    .map(|v| LocalVisit {
                        u: v.url.clone(),
                        t: v.title.clone(),
                        vt: v.visited_at_ms.iter().map(|t| float(*t)).collect(),
                        p: v.profile_sync_id.clone(),
                    })
                    .collect()
            }),
            fetched_due: {
                let mut due = local.fetched_due.clone();
                due.sort();
                due
            },
        };
        let (result, timed_out) = self.with_host(|companion, host, now| {
            companion.cycle(&input, host, now).map(|out| (out, now))
        });
        let (output, now) = match result {
            Ok(out) => out,
            Err(_) if timed_out => return Ok(CycleOutcome::offline(self.chain_seen.get())),
            Err(e) => return Err(SyncError::Sync(e.to_string())),
        };
        let snapshot = output.view.map(|view| Snapshot {
            view,
            synced_at_ms: Some(now),
        });
        if let Some(snapshot) = &snapshot {
            let written = serde_json::to_vec(snapshot)
                .map_err(|e| SyncError::Sync(e.to_string()))
                .and_then(|json| {
                    write_sealed(self.store.as_ref(), &self.keys, LocalFile::Snapshot, &json)
                });
            if written.is_err() {
                self.companion.forget_view();
                return Err(SyncError::CouldNotSave);
            }
        }
        Ok(CycleOutcome {
            status: output.status,
            snapshot,
            received: output
                .received
                .into_iter()
                .map(|r| ReceivedTab {
                    key: r.key,
                    url: r.u,
                    title: r.t,
                    from_device: r.from_name.unwrap_or_default(),
                    from_device_id: r.from,
                    sent_at_ms: crate::js::millis_of(r.at.0),
                    profile_sync_id: r.profile,
                })
                .collect(),
            history_removed: output
                .history_removed
                .into_iter()
                .map(|r| HistoryRemoval {
                    profile_sync_id: Some(r.profile),
                    urls: r.urls,
                    includes_unassigned: r.unassigned,
                })
                .collect(),
            visits_due: output.visits_due,
            pending: output.pending,
            published: output.published as u64,
            changed: output.changed as u64,
            chain_seen: self.chain_seen.get(),
        })
    }

    pub fn cached_snapshot(&self) -> CachedSnapshot {
        if self.retired {
            return CachedSnapshot::Unreadable;
        }
        match read_sealed(self.store.as_ref(), &self.keys, LocalFile::Snapshot) {
            SealedRead::Missing => CachedSnapshot::Missing,
            SealedRead::Opened(data) => serde_json::from_slice::<Snapshot>(&data)
                .map_or(CachedSnapshot::Unreadable, |s| {
                    CachedSnapshot::Read(Box::new(s))
                }),
            SealedRead::Unreadable | SealedRead::Failed => CachedSnapshot::Unreadable,
        }
    }

    pub fn send(
        &mut self,
        url: &str,
        title: &str,
        to_device: &str,
        profile_sync_id: &str,
        key: &str,
    ) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let input = SendInput {
            profile: profile_sync_id.to_owned(),
            key: key.to_owned(),
            u: url.to_owned(),
            t: title.to_owned(),
            to: to_device.to_owned(),
            at: float(self.now()),
        };
        let (result, _) = self.with_host(|companion, host, _| companion.send(&input, host));
        mutated(result).map(|_| ())
    }

    pub fn send_state(&mut self, key: &str) -> Result<SendState, SyncError> {
        self.check_live()?;
        self.load()?;
        self.companion
            .send_published(key)
            .map(|s| s.state)
            .map_err(|e| SyncError::Sync(e.to_string()))
    }

    pub fn acknowledge(&mut self, tabs: &[ReceivedTab]) -> Result<(), SyncError> {
        self.check_live()?;
        if tabs.is_empty() {
            return Ok(());
        }
        self.load()?;
        let items: Vec<ProfileKey> = tabs
            .iter()
            .map(|t| ProfileKey {
                profile: t.profile_sync_id.clone(),
                key: t.key.clone(),
            })
            .collect();
        let (result, _) = self.with_host(|companion, host, _| companion.acknowledge(&items, host));
        saved(result)
    }

    pub fn acknowledge_removals(&mut self, removals: &[HistoryRemoval]) -> Result<(), SyncError> {
        self.check_live()?;
        if removals.is_empty() {
            return Ok(());
        }
        self.load()?;
        let items: Vec<RemovalsDone> = removals
            .iter()
            .filter_map(|r| {
                let mut urls = r.urls.clone();
                urls.sort();
                r.profile_sync_id
                    .clone()
                    .map(|profile| RemovalsDone { profile, urls })
            })
            .collect();
        let (result, _) =
            self.with_host(|companion, host, _| companion.removals_done(&items, host));
        saved(result)
    }

    pub fn add_bookmark(
        &mut self,
        url: &str,
        title: &str,
        profile_sync_id: &str,
    ) -> Result<bool, SyncError> {
        self.check_live()?;
        self.load()?;
        let key = (self.options.file_ids)()?;
        let input = BookmarkInput {
            profile: profile_sync_id.to_owned(),
            key,
            u: url.to_owned(),
            t: title.to_owned(),
            at: float(self.now()),
        };
        let (result, _) = self.with_host(|companion, host, _| companion.add_bookmark(&input, host));
        mutated(result).map(|m| m.existing != Some(true))
    }

    pub fn remove_bookmark(&mut self, key: &str, profile_sync_id: &str) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let input = ProfileKey {
            profile: profile_sync_id.to_owned(),
            key: key.to_owned(),
        };
        let (result, _) =
            self.with_host(|companion, host, _| companion.remove_bookmark(&input, host));
        mutated(result).map(|_| ())
    }

    pub fn save_login(
        &mut self,
        owner: &str,
        origin: &str,
        username: &str,
        sealed: &str,
        profile_sync_id: &str,
    ) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let input = LoginInput {
            profile: profile_sync_id.to_owned(),
            owner: owner.to_owned(),
            origin: origin.to_owned(),
            username: username.to_owned(),
            sealed: sealed.to_owned(),
            at: Some(float(self.now())),
        };
        let (result, _) =
            self.with_host(|companion, host, now| companion.save_login(&input, host, now));
        mutated(result).map(|_| ())
    }

    pub fn seal_password(
        &self,
        password: &str,
        origin: &str,
        username: &str,
    ) -> Result<String, SyncError> {
        self.check_live()?;
        self.keys.seal_password(password, origin, username)
    }

    pub fn open_password(
        &self,
        sealed: &str,
        origin: &str,
        username: &str,
    ) -> Result<Zeroizing<String>, SyncError> {
        self.check_live()?;
        self.keys.open_password(sealed, origin, username)
    }

    pub fn change_folder(
        &mut self,
        folder: Arc<dyn SyncFolder>,
        folder_identity: &str,
    ) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let identity = folder_identity.to_owned();
        let (result, _) = self
            .with_host(|companion, host, now| companion.change_folder(Some(identity), host, now));
        saved(result)?;
        self.folder = folder;
        folder_identity.clone_into(&mut self.folder_identity);
        self.chain_seen.set(false);
        Ok(())
    }

    pub fn forget_view(&mut self) {
        self.companion.forget_view();
    }

    pub fn stop(
        &mut self,
        local: &LocalBrowsing,
        deadline: Option<Instant>,
    ) -> Result<bool, SyncError> {
        self.check_live()?;
        let outcome = match self.cycle(local, true, deadline) {
            Err(SyncError::Cancelled) => {
                self.retire();
                return Ok(false);
            }
            other => other?,
        };
        if outcome.status == ChainStatus::Unavailable {
            self.retire();
            return Ok(false);
        }
        self.forget();
        Ok(true)
    }

    pub fn forget(&mut self) {
        self.retire();
        for file in [
            LocalFile::State,
            LocalFile::Journal,
            LocalFile::Snapshot,
            LocalFile::Fresh,
        ] {
            self.store.remove(file).ok();
        }
        *self.journal.borrow_mut() = SyncJournal::default();
    }

    pub fn set_aside(&mut self, reason: &str) {
        self.retire();
        self.set_aside_files(reason, true, true);
    }

    pub fn retire(&mut self) {
        if self.retired {
            return;
        }
        self.retired = true;
        self.cancel.cancel();
        self.companion.unload();
        self.loaded = false;
        self.release();
    }
}

pub struct AsyncSyncEngine {
    engine: Arc<Mutex<SyncEngine>>,
    cancel: CancelToken,
}

impl AsyncSyncEngine {
    pub fn new(engine: SyncEngine) -> AsyncSyncEngine {
        let cancel = engine.cancel_token();
        AsyncSyncEngine {
            engine: Arc::new(Mutex::new(engine)),
            cancel,
        }
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut SyncEngine) -> Result<T, SyncError> + Send + 'static,
    ) -> Result<T, SyncError> {
        let engine = Arc::clone(&self.engine);
        tokio::task::spawn_blocking(move || work(&mut engine.lock()))
            .await
            .map_err(|_| SyncError::Cancelled)?
    }

    pub async fn cycle(
        &self,
        local: LocalBrowsing,
        deadline: Option<Instant>,
    ) -> Result<CycleOutcome, SyncError> {
        let ticket = self.cancel.ticket();
        self.run(move |engine| engine.cycle_since(ticket, &local, false, deadline))
            .await
    }
}
