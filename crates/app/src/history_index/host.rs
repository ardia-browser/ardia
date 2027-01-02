use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use browsing::history_index::IndexStatus;
use crypto::{Backend, Crypto, KEY_BYTES};
use engine::EngineTabId;
use futures::channel::oneshot;
use parking_lot::Mutex;
use state::{ProfileId, TabId};
use storage::full_text::{
    Change, Deletions, FullTextStore, FullTextWorker, IndexPolicy, Reply, Unchanged,
};
use zeroize::Zeroizing;

use crate::coordinator::AppCoordinator;
use crate::secrets::{SecretRead, SecretStore};

pub const DB_FILE_NAME: &str = "HistoryFullText.db";
pub const KEY_ACCOUNT: &str = "history-full-text-index-key";
const RETRY_AFTER: Duration = Duration::from_secs(60);
const MAX_WAITING_JOBS: usize = 64;

pub(super) type Job = Box<dyn FnOnce(Option<&FullTextWorker>) + Send>;

#[derive(Default)]
pub(super) enum Stage {
    #[default]
    Off,
    Opening,
    Ready(Arc<FullTextWorker>),
    Failed(IndexStatus, Instant),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Urgency {
    Routine,
    Asked,
    Deletion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Chromium(EngineTabId, i64),
    WebKit,
}

pub(super) enum Access {
    Now(Arc<FullTextWorker>, Job),
    Refused(Job),
    Queued { open: bool },
}

pub(super) struct Heard {
    pub tab: TabId,
    pub profile: ProfileId,
    pub unchanged: Unchanged,
    pub raw: String,
}

impl Heard {
    pub fn revokes(&self) -> bool {
        self.raw.contains("\"revoked\":[")
    }
}

#[derive(Default)]
pub struct HistoryIndexHost {
    pub(super) stage: Stage,
    pub(super) policy: IndexPolicy,
    pub(super) epoch: u64,
    pub(super) deletions: Deletions,
    pub(super) revision: u64,
    pub(super) follows: HashMap<TabId, u64>,
    pub(super) collectors: HashMap<TabId, Place>,
    pub(super) next_follow: u64,
    pub(super) captures: VecDeque<Heard>,
    pub(super) storing: bool,
    pub(super) misses: HashMap<TabId, u32>,
    waiting: Vec<(Urgency, Job)>,
    retired: Vec<Arc<FullTextWorker>>,
    wipes_wanted: u64,
    wipes_done: u64,
    disk: Arc<Mutex<()>>,
}

impl HistoryIndexHost {
    pub fn status(&self) -> IndexStatus {
        match &self.stage {
            Stage::Off => IndexStatus::Off,
            Stage::Opening => IndexStatus::Opening,
            Stage::Ready(_) => IndexStatus::Ready,
            Stage::Failed(status, _) => *status,
        }
    }

    pub(crate) fn forget_tab(&mut self, tab: &TabId) {
        self.follows.remove(tab);
        self.collectors.remove(tab);
        self.misses.remove(tab);
    }

    pub(super) fn enabled(&self) -> bool {
        !matches!(self.stage, Stage::Off)
    }

    pub(super) fn settled(&self) -> bool {
        self.wipes_done == self.wipes_wanted && self.retired.is_empty()
    }

    pub(super) fn access(&mut self, urgency: Urgency, job: Job) -> Access {
        match &self.stage {
            Stage::Ready(worker) => return Access::Now(Arc::clone(worker), job),
            Stage::Off => return Access::Refused(job),
            Stage::Failed(_, at) if urgency == Urgency::Routine && at.elapsed() < RETRY_AFTER => {
                return Access::Refused(job);
            }
            Stage::Opening | Stage::Failed(..) => {}
        }
        if urgency == Urgency::Routine && self.waiting.len() >= MAX_WAITING_JOBS {
            return Access::Refused(job);
        }
        self.waiting.push((urgency, job));
        let open = !matches!(self.stage, Stage::Opening);
        self.stage = Stage::Opening;
        Access::Queued { open }
    }

    pub(super) fn turn_off(&mut self) -> Vec<(Urgency, Job)> {
        if let Stage::Ready(worker) = std::mem::take(&mut self.stage) {
            self.retired.push(worker);
        }
        self.epoch += 1;
        self.deletions.note();
        self.wipes_wanted += 1;
        self.follows.clear();
        self.captures.clear();
        std::mem::take(&mut self.waiting)
    }

    pub(super) fn finish_opening(
        &mut self,
        epoch: u64,
        opened: &Result<Arc<FullTextWorker>, IndexStatus>,
    ) -> Option<Vec<(Urgency, Job)>> {
        if self.epoch != epoch || !matches!(self.stage, Stage::Opening) {
            return None;
        }
        let waiting = std::mem::take(&mut self.waiting);
        match opened {
            Ok(worker) if waiting.is_empty() => {
                worker.set_policy(self.policy.clone());
                self.stage = Stage::Ready(Arc::clone(worker));
            }
            Ok(_) => {}
            Err(status) => {
                if waiting
                    .iter()
                    .any(|(urgency, _)| *urgency == Urgency::Deletion)
                {
                    self.wipes_wanted += 1;
                }
                self.stage = Stage::Failed(*status, Instant::now());
            }
        }
        Some(waiting)
    }
}

pub(super) fn settle_disk(host: &Mutex<HistoryIndexHost>, path: &Path) -> bool {
    let (retired, wanted, done) = {
        let mut host = host.lock();
        (
            std::mem::take(&mut host.retired),
            host.wipes_wanted,
            host.wipes_done,
        )
    };
    for worker in retired {
        worker.stop();
    }
    if wanted == done {
        return true;
    }
    let wiped = FullTextStore::wipe(path);
    if let Err(error) = &wiped {
        log::warn!("the history index couldn't be deleted: {error}");
        return false;
    }
    host.lock().wipes_done = wanted;
    true
}

pub(super) fn open_worker(
    path: PathBuf,
    data_dir: &Path,
    scratch: bool,
    policy: IndexPolicy,
    app: Weak<AppCoordinator>,
) -> Result<Arc<FullTextWorker>, IndexStatus> {
    let key = load_or_create_master_key(data_dir, scratch).ok_or(IndexStatus::KeyUnavailable)?;
    FullTextWorker::spawn(
        path,
        &key,
        storage::full_text::DEFAULT_QUEUE_CAPACITY,
        policy,
        Arc::new(state::store::now_ms),
        Arc::new(move |change| {
            if let Some(app) = app.upgrade() {
                match change {
                    Change::Stored => app.history_index_grew(),
                    Change::Removed => app.history_index_changed(),
                }
            }
        }),
    )
    .map(Arc::new)
    .map_err(|error| {
        log::warn!("the history index didn't open: {error}");
        IndexStatus::Unavailable
    })
}

pub(super) fn disk_lock(host: &Mutex<HistoryIndexHost>) -> Arc<Mutex<()>> {
    Arc::clone(&host.lock().disk)
}

pub fn load_or_create_master_key(
    data_dir: &Path,
    scratch: bool,
) -> Option<Zeroizing<[u8; KEY_BYTES]>> {
    let store = SecretStore::for_instance(Some(data_dir), scratch);
    match store.read(KEY_ACCOUNT) {
        SecretRead::Found(encoded) => {
            let bytes = Zeroizing::new(STANDARD.decode(encoded.trim()).ok()?);
            let raw = <[u8; KEY_BYTES]>::try_from(bytes.as_slice()).ok()?;
            Some(Zeroizing::new(raw))
        }
        SecretRead::Error => None,
        SecretRead::Missing => {
            let mut key = Zeroizing::new([0u8; KEY_BYTES]);
            Backend::fill_random(&mut *key).ok()?;
            let encoded = Zeroizing::new(STANDARD.encode(*key));
            store.set(KEY_ACCOUNT, &encoded).then_some(key)
        }
    }
}

pub(super) struct Answer<T> {
    pub to: oneshot::Sender<Result<T, IndexStatus>>,
    pub app: Weak<AppCoordinator>,
}

impl<T: Send + 'static> Reply<T> for Answer<T> {
    fn abandoned(&self) -> bool {
        self.to.is_canceled()
    }

    fn answer(self: Box<Self>, result: storage::error::Result<T>) {
        self.send(result.map_err(|_| IndexStatus::Unavailable));
    }
}

impl<T> Answer<T> {
    pub fn send(self, result: Result<T, IndexStatus>) {
        let _ = self.to.send(result);
        if let Some(app) = self.app.upgrade() {
            app.wake();
        }
    }
}
