use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::SyncSender;
use std::thread::JoinHandle;

use ardia_browsing_core::history_index::{FullTextHit, ParsedQuery};
use ardia_crypto::KEY_BYTES;
use parking_lot::{Condvar, Mutex};

use crate::error::{Result, StorageError};
use crate::full_text::{FullTextStore, IndexDocument};
use crate::platform;

pub const DEFAULT_QUEUE_CAPACITY: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedIndexDocument {
    pub profile: String,
    pub url: String,
    pub title: String,
    pub body: String,
    pub visited_ms: i64,
    pub retention_days: u32,
    pub now_ms: i64,
}

pub struct BoundedQueue<T> {
    items: VecDeque<T>,
    capacity: usize,
    dropped: u64,
}

impl<T> BoundedQueue<T> {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            items: VecDeque::with_capacity(cap),
            capacity: cap,
            dropped: 0,
        }
    }

    pub fn try_push(&mut self, item: T) -> bool {
        if self.items.len() >= self.capacity {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        self.items.push_back(item);
        true
    }

    pub fn pop(&mut self) -> Option<T> {
        self.items.pop_front()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

enum ControlOp {
    Search {
        profile: String,
        query: ParsedQuery,
        limit: usize,
        reply: SyncSender<Vec<FullTextHit>>,
    },
    PurgeSite(String),
    PurgeUrls {
        profile: String,
        urls: Vec<String>,
    },
    PurgeRange {
        profile: String,
        since_ms: Option<i64>,
        until_ms: i64,
    },
    PurgeProfile(String),
    PruneExpired {
        retention_days: u32,
        now_ms: i64,
    },
    Flush(SyncSender<()>),
    WipeAndStop(SyncSender<()>),
}

struct WorkerInbox {
    index: BoundedQueue<OwnedIndexDocument>,
    control: VecDeque<ControlOp>,
    shutdown: bool,
}

struct WorkerShared {
    inbox: Mutex<WorkerInbox>,
    wake: Condvar,
}

pub struct FullTextWorker {
    shared: Arc<WorkerShared>,
    thread: Option<JoinHandle<()>>,
}

impl FullTextWorker {
    pub fn spawn(path: PathBuf, master_key: [u8; KEY_BYTES], capacity: usize) -> Result<Self> {
        let store = FullTextStore::open(&path, &master_key)?;
        let shared = Arc::new(WorkerShared {
            inbox: Mutex::new(WorkerInbox {
                index: BoundedQueue::new(capacity),
                control: VecDeque::new(),
                shutdown: false,
            }),
            wake: Condvar::new(),
        });
        let runner = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("ardia-history-index".to_owned())
            .spawn(move || worker_loop(runner, store, path))
            .map_err(|e| StorageError::io("ardia-history-index", e))?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn try_index(&self, doc: OwnedIndexDocument) -> bool {
        let mut inbox = self.shared.inbox.lock();
        if inbox.shutdown {
            return false;
        }
        let queued = inbox.index.try_push(doc);
        drop(inbox);
        if queued {
            self.shared.wake.notify_one();
        }
        queued
    }

    pub fn dropped_count(&self) -> u64 {
        self.shared.inbox.lock().index.dropped()
    }

    pub fn search(
        &self,
        profile: String,
        query: ParsedQuery,
        limit: usize,
        reply: SyncSender<Vec<FullTextHit>>,
    ) {
        self.push_control(ControlOp::Search {
            profile,
            query,
            limit,
            reply,
        });
    }

    pub fn purge_site(&self, domain: String) {
        self.push_control(ControlOp::PurgeSite(domain));
    }

    pub fn purge_urls(&self, profile: String, urls: Vec<String>) {
        self.push_control(ControlOp::PurgeUrls { profile, urls });
    }

    pub fn purge_range(&self, profile: String, since_ms: Option<i64>, until_ms: i64) {
        self.push_control(ControlOp::PurgeRange {
            profile,
            since_ms,
            until_ms,
        });
    }

    pub fn purge_profile(&self, profile: String) {
        self.push_control(ControlOp::PurgeProfile(profile));
    }

    pub fn prune_expired(&self, retention_days: u32, now_ms: i64) {
        self.push_control(ControlOp::PruneExpired {
            retention_days,
            now_ms,
        });
    }

    pub fn flush(&self) {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.push_control(ControlOp::Flush(tx));
        let _ = rx.recv();
    }

    pub fn wipe_and_stop(mut self) {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        {
            let mut inbox = self.shared.inbox.lock();
            inbox.index.clear();
            inbox.control.push_back(ControlOp::WipeAndStop(tx));
            inbox.shutdown = true;
        }
        self.shared.wake.notify_one();
        let _ = rx.recv();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }

    fn push_control(&self, op: ControlOp) {
        let mut inbox = self.shared.inbox.lock();
        if inbox.shutdown {
            return;
        }
        inbox.control.push_back(op);
        drop(inbox);
        self.shared.wake.notify_one();
    }
}

impl Drop for FullTextWorker {
    fn drop(&mut self) {
        {
            let mut inbox = self.shared.inbox.lock();
            inbox.shutdown = true;
        }
        self.shared.wake.notify_one();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn worker_loop(shared: Arc<WorkerShared>, mut store: FullTextStore, path: PathBuf) {
    let _ = platform::lower_current_thread();
    loop {
        let next = {
            let mut inbox = shared.inbox.lock();
            while inbox.control.is_empty() && inbox.index.is_empty() && !inbox.shutdown {
                shared.wake.wait(&mut inbox);
            }
            if let Some(op) = inbox.control.pop_front() {
                Some(Ok(op))
            } else {
                inbox.index.pop().map(Err)
            }
        };
        match next {
            None => break,
            Some(Ok(ControlOp::Search {
                profile,
                query,
                limit,
                reply,
            })) => {
                let hits = store.search(&profile, &query, limit).unwrap_or_default();
                let _ = reply.send(hits);
            }
            Some(Ok(ControlOp::PurgeSite(domain))) => {
                let _ = store.purge_site_all_profiles(&domain);
            }
            Some(Ok(ControlOp::PurgeUrls { profile, urls })) => {
                let _ = store.purge_urls(&profile, &urls);
            }
            Some(Ok(ControlOp::PurgeRange {
                profile,
                since_ms,
                until_ms,
            })) => {
                let _ = store.purge_range(&profile, since_ms, until_ms);
            }
            Some(Ok(ControlOp::PurgeProfile(profile))) => {
                let _ = store.purge_profile(&profile);
            }
            Some(Ok(ControlOp::PruneExpired {
                retention_days,
                now_ms,
            })) => {
                let _ = store.prune_expired(retention_days, now_ms);
            }
            Some(Ok(ControlOp::Flush(reply))) => {
                let _ = reply.send(());
            }
            Some(Ok(ControlOp::WipeAndStop(reply))) => {
                drop(store);
                let _ = FullTextStore::wipe(&path);
                let _ = reply.send(());
                return;
            }
            Some(Err(doc)) => {
                let input = IndexDocument {
                    profile: &doc.profile,
                    url: &doc.url,
                    title: &doc.title,
                    body: &doc.body,
                    visited_ms: doc.visited_ms,
                };
                let _ = store.upsert(&input, doc.retention_days, doc.now_ms);
            }
        }
    }
}
