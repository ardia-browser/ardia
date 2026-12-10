use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_mobile_sync::companion::View;
use ardia_mobile_sync::companion::send_state::SendState;
use ardia_mobile_sync::engine::{CachedSnapshot, FolderCheck};
use ardia_mobile_sync::{
    ChainStatus, CycleOutcome, EngineOptions, FolderEntry, FolderError, FsFolder, FsStore,
    HistoryRemoval, LocalBrowsing, LocalFile, ReceivedTab, Snapshot, StoreError, SyncEngine,
    SyncError,
};
use parking_lot::Mutex;
use zeroize::Zeroizing;

use ardia_mobile_store::now_ms;

use crate::core::{Inner, checked_dir};
use crate::error::{CoreError, CoreResult, InvalidReason, SyncCode};
use crate::events::CoreEvent;
use crate::omnibox::CustomEngine;
use crate::worker::Lane;

const LONGEST_SYNC_TEXT: usize = 8 * 1024;
const LONGEST_ASIDE_REASON: usize = 32;
const LONGEST_DEADLINE_MS: u32 = 10 * 60 * 1000;
const FOREGROUND_DEADLINE_MS: u32 = 2 * 60 * 1000;
const MOST_GHOSTS: usize = 64;
const ENTROPY_BYTES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum SyncFolderError {
    #[error("missing")]
    Missing,
    #[error("timed out")]
    TimedOut,
    #[error("too large")]
    TooLarge,
    #[error("exists")]
    Exists,
    #[error("unavailable")]
    Unavailable,
    #[error("unexpected")]
    Unexpected,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for SyncFolderError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Unexpected
    }
}

impl From<SyncFolderError> for FolderError {
    fn from(error: SyncFolderError) -> Self {
        match error {
            SyncFolderError::Missing => Self::Missing,
            SyncFolderError::TimedOut => Self::TimedOut,
            SyncFolderError::TooLarge => Self::TooLarge,
            SyncFolderError::Exists => Self::Exists,
            SyncFolderError::Unavailable => Self::Io("unavailable".to_owned()),
            SyncFolderError::Unexpected => Self::Io("unexpected".to_owned()),
        }
    }
}

impl From<FolderError> for SyncFolderError {
    fn from(error: FolderError) -> Self {
        match error {
            FolderError::Missing => Self::Missing,
            FolderError::TimedOut => Self::TimedOut,
            FolderError::TooLarge => Self::TooLarge,
            FolderError::Exists => Self::Exists,
            FolderError::Io(_) => Self::Unavailable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum LocalStoreError {
    #[error("unavailable")]
    Unavailable,
    #[error("unexpected")]
    Unexpected,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for LocalStoreError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Unexpected
    }
}

impl From<LocalStoreError> for StoreError {
    fn from(error: LocalStoreError) -> Self {
        match error {
            LocalStoreError::Unavailable => Self::Io("unavailable".to_owned()),
            LocalStoreError::Unexpected => Self::Io("unexpected".to_owned()),
        }
    }
}

impl From<StoreError> for LocalStoreError {
    fn from(_: StoreError) -> Self {
        Self::Unavailable
    }
}

#[uniffi::export(rust, foreign)]
pub trait SyncFolder: Send + Sync {
    fn list(&self, path: String) -> Result<Vec<FolderEntry>, SyncFolderError>;
    fn read(&self, path: String, max_bytes: u64) -> Result<Vec<u8>, SyncFolderError>;
    fn write(&self, path: String, bytes: Vec<u8>) -> Result<(), SyncFolderError>;
    fn create_directory(&self, path: String) -> Result<(), SyncFolderError>;
    fn remove(&self, path: String) -> Result<(), SyncFolderError>;
    fn start_download(&self, path: String);
}

#[uniffi::export(rust, foreign)]
pub trait LocalStore: Send + Sync {
    fn read(&self, file: LocalFile) -> Result<Option<Vec<u8>>, LocalStoreError>;
    fn write(&self, file: LocalFile, bytes: Vec<u8>) -> Result<(), LocalStoreError>;
    fn remove(&self, file: LocalFile) -> Result<(), LocalStoreError>;
    fn set_aside(&self, file: LocalFile, reason: String) -> Result<(), LocalStoreError>;
}

pub(crate) struct FolderBridge(pub(crate) Arc<dyn SyncFolder>);

impl ardia_mobile_sync::SyncFolder for FolderBridge {
    fn list(&self, path: &str) -> Result<Vec<FolderEntry>, FolderError> {
        Ok(self.0.list(path.to_owned())?)
    }

    fn read(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FolderError> {
        let bytes = self.0.read(path.to_owned(), max_bytes)?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > max_bytes {
            return Err(FolderError::TooLarge);
        }
        Ok(bytes)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FolderError> {
        Ok(self.0.write(path.to_owned(), bytes.to_vec())?)
    }

    fn create_directory(&self, path: &str) -> Result<(), FolderError> {
        Ok(self.0.create_directory(path.to_owned())?)
    }

    fn remove(&self, path: &str) -> Result<(), FolderError> {
        Ok(self.0.remove(path.to_owned())?)
    }

    fn start_download(&self, path: &str) {
        self.0.start_download(path.to_owned());
    }
}

struct StoreBridge(Arc<dyn LocalStore>);

impl ardia_mobile_sync::LocalStore for StoreBridge {
    fn read(&self, file: LocalFile) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.0.read(file)?)
    }

    fn write(&self, file: LocalFile, bytes: &[u8]) -> Result<(), StoreError> {
        Ok(self.0.write(file, bytes.to_vec())?)
    }

    fn remove(&self, file: LocalFile) -> Result<(), StoreError> {
        Ok(self.0.remove(file)?)
    }

    fn set_aside(&self, file: LocalFile, reason: &str) -> Result<(), StoreError> {
        Ok(self.0.set_aside(file, reason.to_owned())?)
    }
}

struct PlainFolder(FsFolder);

impl SyncFolder for PlainFolder {
    fn list(&self, path: String) -> Result<Vec<FolderEntry>, SyncFolderError> {
        Ok(ardia_mobile_sync::SyncFolder::list(&self.0, &path)?)
    }

    fn read(&self, path: String, max_bytes: u64) -> Result<Vec<u8>, SyncFolderError> {
        Ok(ardia_mobile_sync::SyncFolder::read(
            &self.0, &path, max_bytes,
        )?)
    }

    fn write(&self, path: String, bytes: Vec<u8>) -> Result<(), SyncFolderError> {
        Ok(ardia_mobile_sync::SyncFolder::write(
            &self.0, &path, &bytes,
        )?)
    }

    fn create_directory(&self, path: String) -> Result<(), SyncFolderError> {
        Ok(ardia_mobile_sync::SyncFolder::create_directory(
            &self.0, &path,
        )?)
    }

    fn remove(&self, path: String) -> Result<(), SyncFolderError> {
        Ok(ardia_mobile_sync::SyncFolder::remove(&self.0, &path)?)
    }

    fn start_download(&self, path: String) {
        ardia_mobile_sync::SyncFolder::start_download(&self.0, &path);
    }
}

struct PlainStore(FsStore);

impl LocalStore for PlainStore {
    fn read(&self, file: LocalFile) -> Result<Option<Vec<u8>>, LocalStoreError> {
        Ok(ardia_mobile_sync::LocalStore::read(&self.0, file)?)
    }

    fn write(&self, file: LocalFile, bytes: Vec<u8>) -> Result<(), LocalStoreError> {
        Ok(ardia_mobile_sync::LocalStore::write(&self.0, file, &bytes)?)
    }

    fn remove(&self, file: LocalFile) -> Result<(), LocalStoreError> {
        Ok(ardia_mobile_sync::LocalStore::remove(&self.0, file)?)
    }

    fn set_aside(&self, file: LocalFile, reason: String) -> Result<(), LocalStoreError> {
        Ok(ardia_mobile_sync::LocalStore::set_aside(
            &self.0, file, &reason,
        )?)
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SyncSearch {
    pub engine_id: String,
    pub custom_url: Option<String>,
    pub custom_engines: Vec<CustomEngine>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SyncView {
    pub devices: Vec<ardia_mobile_sync::companion::view::ViewDevice>,
    pub profiles: Vec<ardia_mobile_sync::companion::view::ViewProfile>,
    pub logins: Vec<ardia_mobile_sync::companion::logins::ViewLoginOwner>,
    pub logins_truncated: bool,
    pub search: Option<SyncSearch>,
    pub look: Option<ardia_mobile_sync::companion::view::ViewLook>,
}

impl From<View> for SyncView {
    fn from(view: View) -> Self {
        Self {
            devices: view.devices,
            profiles: view.profiles,
            logins: view.logins,
            logins_truncated: view.logins_truncated,
            search: view.search.map(|search| SyncSearch {
                engine_id: search.engine_id,
                custom_url: search.custom_url,
                custom_engines: search
                    .custom_engines
                    .into_iter()
                    .map(|engine| CustomEngine {
                        id: engine.id,
                        name: engine.name,
                        keyword: engine.keyword,
                        url: engine.url,
                    })
                    .collect(),
            }),
            look: view.look,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SyncSnapshot {
    pub view: SyncView,
    pub synced_at_ms: Option<i64>,
}

impl From<Snapshot> for SyncSnapshot {
    fn from(snapshot: Snapshot) -> Self {
        Self {
            view: snapshot.view.into(),
            synced_at_ms: snapshot.synced_at_ms,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
#[expect(clippy::large_enum_variant)]
pub enum CachedSyncView {
    Missing,
    Read { snapshot: SyncSnapshot },
    Unreadable,
}

impl From<CachedSnapshot> for CachedSyncView {
    fn from(cached: CachedSnapshot) -> Self {
        match cached {
            CachedSnapshot::Missing => Self::Missing,
            CachedSnapshot::Read(snapshot) => Self::Read {
                snapshot: (*snapshot).into(),
            },
            CachedSnapshot::Unreadable => Self::Unreadable,
        }
    }
}

#[derive(uniffi::Record)]
pub struct SyncStarted {
    pub session: Arc<SyncSession>,
    pub cached: CachedSyncView,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SyncCycle {
    pub status: ChainStatus,
    pub snapshot: Option<SyncSnapshot>,
    pub received: Vec<ReceivedTab>,
    pub history_removed: Vec<HistoryRemoval>,
    pub visits_due: Vec<String>,
    pub pending: u64,
    pub published: u64,
    pub changed: u64,
    pub chain_seen: bool,
}

impl From<CycleOutcome> for SyncCycle {
    fn from(outcome: CycleOutcome) -> Self {
        Self {
            status: outcome.status,
            snapshot: outcome.snapshot.map(SyncSnapshot::from),
            received: outcome.received,
            history_removed: outcome.history_removed,
            visits_due: outcome.visits_due,
            pending: outcome.pending,
            published: outcome.published,
            changed: outcome.changed,
            chain_seen: outcome.chain_seen,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SyncAttention {
    StateUnreadable,
    ChainMissing,
}

#[derive(Clone, uniffi::Record)]
pub struct SyncStart {
    pub device_id: String,
    pub entropy: Vec<u8>,
    pub folder_identity: String,
    pub chain_seen: bool,
}

impl std::fmt::Debug for SyncStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncStart")
            .field("device_id", &self.device_id)
            .field("entropy", &"<redacted>")
            .field("folder_identity", &self.folder_identity)
            .field("chain_seen", &self.chain_seen)
            .finish()
    }
}

impl From<SyncError> for CoreError {
    fn from(error: SyncError) -> Self {
        let code = match error {
            SyncError::Cancelled => return Self::Cancelled,
            SyncError::CouldNotSave | SyncError::Store(_) => SyncCode::CouldNotSave,
            SyncError::Refused => SyncCode::Refused,
            SyncError::Retired => SyncCode::Retired,
            SyncError::EngineAlreadyRunning => SyncCode::AlreadyRunning,
            SyncError::StateUnavailable => SyncCode::StateUnavailable,
            SyncError::StateUnreadable => SyncCode::StateUnreadable,
            SyncError::Phrase(_) => SyncCode::WrongPhrase,
            SyncError::Keys => SyncCode::BadKeys,
            SyncError::Random => SyncCode::NoRandom,
            SyncError::Sealed => SyncCode::Damaged,
            SyncError::Folder(FolderError::Missing) => SyncCode::FolderMissing,
            SyncError::Folder(FolderError::TimedOut) => SyncCode::FolderTimedOut,
            SyncError::Folder(FolderError::TooLarge) => SyncCode::FolderTooLarge,
            SyncError::Folder(FolderError::Exists | FolderError::Io(_)) => {
                SyncCode::FolderUnavailable
            }
            SyncError::Sync(_) => SyncCode::Failed,
        };
        Self::Sync { code }
    }
}

pub(crate) fn checked_text(text: &str, field: &str) -> CoreResult<()> {
    if text.len() > LONGEST_SYNC_TEXT {
        return Err(CoreError::TooLarge {
            field: field.to_owned(),
            limit: LONGEST_SYNC_TEXT as u64,
        });
    }
    if text.chars().any(char::is_control) {
        return Err(CoreError::invalid(field, InvalidReason::ControlCharacters));
    }
    Ok(())
}

fn cycle_deadline(deadline_ms: Option<u32>) -> Instant {
    let ms = deadline_ms.map_or(FOREGROUND_DEADLINE_MS, |ms| ms.min(LONGEST_DEADLINE_MS));
    Instant::now() + Duration::from_millis(u64::from(ms))
}

fn checked_entropy(entropy: &[u8]) -> CoreResult<()> {
    if entropy.len() == ENTROPY_BYTES {
        Ok(())
    } else {
        Err(CoreError::Sync {
            code: SyncCode::BadKeys,
        })
    }
}

fn checked_reason(reason: &str) -> CoreResult<()> {
    let clean = !reason.is_empty()
        && reason.len() <= LONGEST_ASIDE_REASON
        && reason
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if clean {
        Ok(())
    } else {
        Err(CoreError::invalid("reason", InvalidReason::NotAllowed))
    }
}

#[derive(uniffi::Object)]
pub struct SyncSession {
    inner: Arc<Inner>,
    lane: Lane,
    engine: Arc<Mutex<SyncEngine>>,
    cancel: ardia_mobile_sync::CancelToken,
    device_id: String,
}

impl SyncSession {
    pub(crate) async fn start(
        inner: Arc<Inner>,
        start: SyncStart,
        folder: Arc<dyn SyncFolder>,
        store: Arc<dyn LocalStore>,
    ) -> CoreResult<SyncStarted> {
        let SyncStart {
            device_id,
            entropy,
            folder_identity,
            chain_seen,
        } = start;
        let entropy = Zeroizing::new(entropy);
        checked_entropy(&entropy)?;
        checked_text(&device_id, "device id")?;
        checked_text(&folder_identity, "folder identity")?;
        let options = EngineOptions {
            chain_seen,
            ..EngineOptions::default()
        };
        let opening_device = device_id.clone();
        let (engine, cached) = inner
            .worker
            .run(move || {
                let engine = SyncEngine::new(
                    &opening_device,
                    &entropy,
                    Arc::new(FolderBridge(folder)),
                    &folder_identity,
                    Arc::new(StoreBridge(store)),
                    options,
                )?;
                let cached = engine.cached_snapshot();
                Ok((engine, cached))
            })
            .await?;
        let cancel = engine.cancel_token();
        let engine = Arc::new(Mutex::new(engine));
        inner.desk.attach(&engine);
        if let CachedSnapshot::Read(snapshot) = &cached {
            inner.spaces.learn(&snapshot.view, &inner.hub);
        }
        let lane = Lane::new("ardia-sync")?;
        let session = Arc::new(Self {
            inner,
            lane,
            engine,
            cancel,
            device_id,
        });
        Ok(SyncStarted {
            session,
            cached: cached.into(),
        })
    }

    async fn with_engine<T, F>(&self, work: F) -> CoreResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut SyncEngine) -> CoreResult<T> + Send + 'static,
    {
        let engine = Arc::clone(&self.engine);
        self.lane.run(move || work(&mut engine.lock())).await
    }

    fn announce(&self, outcome: &CycleOutcome) {
        let hub = &self.inner.hub;
        hub.send(CoreEvent::SyncStatusChanged {
            status: outcome.status,
            chain_seen: outcome.chain_seen,
            pending: outcome.pending,
        });
        if let Some(snapshot) = &outcome.snapshot {
            hub.send(CoreEvent::SyncViewChanged);
            self.inner.spaces.learn(&snapshot.view, hub);
        }
        if outcome.status == ChainStatus::Missing && outcome.chain_seen {
            hub.send(CoreEvent::SyncNeedsAttention {
                reason: SyncAttention::ChainMissing,
            });
        }
    }
}

#[uniffi::export]
impl SyncSession {
    #[must_use]
    pub fn device_id(&self) -> String {
        self.device_id.clone()
    }

    #[must_use]
    pub fn chain_seen(&self) -> bool {
        self.engine
            .try_lock()
            .is_some_and(|engine| engine.chain_seen())
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub async fn cycle(
        &self,
        local: LocalBrowsing,
        retiring: bool,
        deadline_ms: Option<u32>,
    ) -> CoreResult<SyncCycle> {
        let ticket = self.cancel.ticket();
        checked_text(&local.device_name, "device name")?;
        let deadline = cycle_deadline(deadline_ms);
        let desk = self.inner.desk.clone();
        let outcome = self
            .with_engine(move |engine| {
                desk.drain_quietly(engine, now_ms());
                let outcome = engine.cycle_since(ticket, &local, retiring, Some(deadline));
                desk.drain_quietly(engine, now_ms());
                Ok(outcome)
            })
            .await?;
        match outcome {
            Ok(outcome) => {
                self.announce(&outcome);
                Ok(outcome.into())
            }
            Err(error) => {
                if error == SyncError::StateUnreadable {
                    self.inner.hub.send(CoreEvent::SyncNeedsAttention {
                        reason: SyncAttention::StateUnreadable,
                    });
                }
                Err(error.into())
            }
        }
    }

    pub async fn cached_snapshot(&self) -> CoreResult<CachedSyncView> {
        self.with_engine(|engine| Ok(engine.cached_snapshot().into()))
            .await
    }

    pub async fn send(
        &self,
        url: String,
        title: String,
        to_device: String,
        profile_sync_id: String,
        key: String,
    ) -> CoreResult<()> {
        for (text, field) in [
            (&url, "url"),
            (&title, "title"),
            (&to_device, "device"),
            (&profile_sync_id, "profile"),
            (&key, "key"),
        ] {
            checked_text(text, field)?;
        }
        self.with_engine(move |engine| {
            Ok(engine.send(&url, &title, &to_device, &profile_sync_id, &key)?)
        })
        .await
    }

    pub async fn send_state(&self, key: String) -> CoreResult<SendState> {
        checked_text(&key, "key")?;
        self.with_engine(move |engine| Ok(engine.send_state(&key)?))
            .await
    }

    pub async fn acknowledge(&self, tabs: Vec<ReceivedTab>) -> CoreResult<()> {
        self.with_engine(move |engine| Ok(engine.acknowledge(&tabs)?))
            .await
    }

    pub async fn acknowledge_removals(&self, removals: Vec<HistoryRemoval>) -> CoreResult<()> {
        self.with_engine(move |engine| Ok(engine.acknowledge_removals(&removals)?))
            .await
    }

    pub async fn add_bookmark(
        &self,
        url: String,
        title: String,
        profile_sync_id: String,
    ) -> CoreResult<bool> {
        checked_text(&url, "url")?;
        checked_text(&title, "title")?;
        checked_text(&profile_sync_id, "profile")?;
        self.with_engine(move |engine| Ok(engine.add_bookmark(&url, &title, &profile_sync_id)?))
            .await
    }

    pub async fn remove_bookmark(&self, key: String, profile_sync_id: String) -> CoreResult<()> {
        checked_text(&key, "key")?;
        checked_text(&profile_sync_id, "profile")?;
        self.with_engine(move |engine| Ok(engine.remove_bookmark(&key, &profile_sync_id)?))
            .await
    }

    pub async fn save_login(
        &self,
        owner: String,
        origin: String,
        username: String,
        sealed: String,
        profile_sync_id: String,
    ) -> CoreResult<()> {
        for (text, field) in [
            (&owner, "owner"),
            (&origin, "origin"),
            (&username, "username"),
            (&sealed, "sealed"),
            (&profile_sync_id, "profile"),
        ] {
            checked_text(text, field)?;
        }
        self.with_engine(move |engine| {
            Ok(engine.save_login(&owner, &origin, &username, &sealed, &profile_sync_id)?)
        })
        .await
    }

    pub async fn seal_password(
        &self,
        password: String,
        origin: String,
        username: String,
    ) -> CoreResult<String> {
        let password = Zeroizing::new(password);
        checked_text(&password, "password")?;
        checked_text(&origin, "origin")?;
        checked_text(&username, "username")?;
        self.with_engine(move |engine| Ok(engine.seal_password(&password, &origin, &username)?))
            .await
    }

    pub async fn open_password(
        &self,
        sealed: String,
        origin: String,
        username: String,
    ) -> CoreResult<String> {
        checked_text(&sealed, "sealed")?;
        self.with_engine(move |engine| {
            let opened = engine.open_password(&sealed, &origin, &username)?;
            Ok(opened.as_str().to_owned())
        })
        .await
    }

    pub async fn change_folder(
        &self,
        folder: Arc<dyn SyncFolder>,
        folder_identity: String,
    ) -> CoreResult<()> {
        checked_text(&folder_identity, "folder identity")?;
        self.with_engine(move |engine| {
            Ok(engine.change_folder(Arc::new(FolderBridge(folder)), &folder_identity)?)
        })
        .await
    }

    pub async fn forget_view(&self) -> CoreResult<()> {
        self.with_engine(|engine| {
            engine.forget_view();
            Ok(())
        })
        .await
    }

    pub async fn stop(&self, local: LocalBrowsing) -> CoreResult<bool> {
        self.cancel.cancel();
        let deadline = cycle_deadline(None);
        self.with_engine(move |engine| Ok(engine.stop(&local, Some(deadline))?))
            .await
    }

    pub async fn forget(&self) -> CoreResult<()> {
        self.cancel.cancel();
        self.with_engine(|engine| {
            engine.forget();
            Ok(())
        })
        .await
    }

    pub async fn set_aside(&self, reason: String) -> CoreResult<()> {
        checked_reason(&reason)?;
        self.cancel.cancel();
        self.with_engine(move |engine| {
            engine.set_aside(&reason);
            Ok(())
        })
        .await
    }

    pub async fn retire(&self) -> CoreResult<()> {
        self.cancel.cancel();
        self.with_engine(|engine| {
            engine.retire();
            Ok(())
        })
        .await
    }
}

#[uniffi::export]
pub fn sync_generate_entropy() -> CoreResult<Vec<u8>> {
    let entropy = ardia_mobile_sync::keys::generate_entropy()?;
    Ok(entropy.to_vec())
}

#[uniffi::export]
pub fn sync_phrase_of(entropy: Vec<u8>) -> CoreResult<String> {
    let entropy = Zeroizing::new(entropy);
    checked_entropy(&entropy)?;
    let phrase = ardia_mobile_sync::keys::phrase_of(&entropy)?;
    Ok(phrase.as_str().to_owned())
}

#[uniffi::export]
pub fn sync_entropy_of(phrase: String) -> CoreResult<Vec<u8>> {
    let phrase = Zeroizing::new(phrase);
    if phrase.len() > crate::MOST_PHRASE_INPUT {
        return Err(CoreError::TooLarge {
            field: "phrase".to_owned(),
            limit: crate::MOST_PHRASE_INPUT as u64,
        });
    }
    let entropy = ardia_mobile_sync::keys::entropy_of(&phrase).map_err(SyncError::from)?;
    Ok(entropy.to_vec())
}

#[uniffi::export]
pub fn sync_new_device_id() -> CoreResult<String> {
    Ok(ardia_mobile_sync::keys::new_device_id()?)
}

#[uniffi::export]
pub fn sync_check_folder(entropy: Vec<u8>, folder: Arc<dyn SyncFolder>) -> FolderCheck {
    let entropy = Zeroizing::new(entropy);
    SyncEngine::check(&entropy, &FolderBridge(folder))
}

#[uniffi::export]
pub fn sync_prepare_fresh(
    store: Arc<dyn LocalStore>,
    device_id: String,
    ghosts: Vec<String>,
) -> CoreResult<()> {
    checked_text(&device_id, "device id")?;
    if ghosts.len() > MOST_GHOSTS {
        return Err(CoreError::TooLarge {
            field: "ghosts".to_owned(),
            limit: MOST_GHOSTS as u64,
        });
    }
    for ghost in &ghosts {
        checked_text(ghost, "ghost")?;
    }
    Ok(SyncEngine::prepare_fresh(
        &StoreBridge(store),
        &device_id,
        &ghosts,
    )?)
}

#[uniffi::export]
pub fn sync_folder_at(directory: String) -> CoreResult<Arc<dyn SyncFolder>> {
    let path = checked_dir(&directory, "sync folder")?;
    Ok(Arc::new(PlainFolder(FsFolder::new(path))))
}

#[uniffi::export]
pub fn sync_store_at(directory: String) -> CoreResult<Arc<dyn LocalStore>> {
    let path = checked_dir(&directory, "sync store")?;
    Ok(Arc::new(PlainStore(FsStore::new(path))))
}
