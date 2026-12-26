use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender};
use std::thread::JoinHandle;

use ardia_browsing_core::history_index::{
    FullTextHit, ParsedQuery, canonical_url, clamp_retention_days, host_matches_domain,
    normalize_excluded_site, retention_cutoff_ms, url_host,
};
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

    pub(crate) fn front(&self) -> Option<&T> {
        self.items.front()
    }

    pub(crate) fn retain_mut(&mut self, f: impl FnMut(&mut T) -> bool) {
        self.items.retain_mut(f);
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
        reply: SyncSender<Result<Vec<FullTextHit>>>,
    },
    PurgeSite {
        domain: String,
        reply: SyncSender<Result<usize>>,
    },
    PurgeUrls {
        profile: String,
        urls: Vec<String>,
        reply: SyncSender<Result<usize>>,
    },
    PurgeRange {
        profile: String,
        since_ms: Option<i64>,
        until_ms: i64,
        reply: SyncSender<Result<usize>>,
    },
    PurgeProfile {
        profile: String,
        reply: SyncSender<Result<usize>>,
    },
    PruneExpired {
        retention_days: u32,
        now_ms: i64,
        reply: SyncSender<Result<usize>>,
    },
    Flush {
        target_seq: u64,
        reply: SyncSender<()>,
    },
    WipeAndStop(SyncSender<Result<()>>),
}

struct WorkerInbox {
    index: BoundedQueue<(u64, OwnedIndexDocument)>,
    control: VecDeque<ControlOp>,
    next_seq: u64,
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
                next_seq: 0,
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
        let seq = inbox.next_seq;
        let queued = inbox.index.try_push((seq, doc));
        if queued {
            inbox.next_seq = seq.saturating_add(1);
        }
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
    ) -> Receiver<Result<Vec<FullTextHit>>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.push_control(ControlOp::Search {
            profile,
            query,
            limit,
            reply: tx,
        });
        rx
    }

    pub fn purge_site(&self, domain: String) -> Receiver<Result<usize>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let normalized = normalize_excluded_site(&domain);
        let mut inbox = self.shared.inbox.lock();
        if inbox.shutdown {
            return rx;
        }
        if let Some(norm) = normalized {
            inbox.index.retain_mut(|(_, doc)| {
                url_host(&doc.url).is_none_or(|host| !host_matches_domain(&host, &norm))
            });
        }
        inbox
            .control
            .push_back(ControlOp::PurgeSite { domain, reply: tx });
        drop(inbox);
        self.shared.wake.notify_one();
        rx
    }

    pub fn purge_urls(&self, profile: String, urls: Vec<String>) -> Receiver<Result<usize>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let targets: HashSet<String> = urls
            .iter()
            .map(|url| canonical_url(url).to_owned())
            .collect();
        let mut inbox = self.shared.inbox.lock();
        if inbox.shutdown {
            return rx;
        }
        inbox.index.retain_mut(|(_, doc)| {
            !(doc.profile == profile && targets.contains(canonical_url(&doc.url)))
        });
        inbox.control.push_back(ControlOp::PurgeUrls {
            profile,
            urls,
            reply: tx,
        });
        drop(inbox);
        self.shared.wake.notify_one();
        rx
    }

    pub fn purge_range(
        &self,
        profile: String,
        since_ms: Option<i64>,
        until_ms: i64,
    ) -> Receiver<Result<usize>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut inbox = self.shared.inbox.lock();
        if inbox.shutdown {
            return rx;
        }
        inbox.index.retain_mut(|(_, doc)| {
            if doc.profile != profile {
                return true;
            }
            match since_ms {
                Some(since) => !(doc.visited_ms >= since && doc.visited_ms <= until_ms),
                None => false,
            }
        });
        inbox.control.push_back(ControlOp::PurgeRange {
            profile,
            since_ms,
            until_ms,
            reply: tx,
        });
        drop(inbox);
        self.shared.wake.notify_one();
        rx
    }

    pub fn purge_profile(&self, profile: String) -> Receiver<Result<usize>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut inbox = self.shared.inbox.lock();
        if inbox.shutdown {
            return rx;
        }
        inbox.index.retain_mut(|(_, doc)| doc.profile != profile);
        inbox
            .control
            .push_back(ControlOp::PurgeProfile { profile, reply: tx });
        drop(inbox);
        self.shared.wake.notify_one();
        rx
    }

    pub fn prune_expired(&self, retention_days: u32, now_ms: i64) -> Receiver<Result<usize>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let clamped = clamp_retention_days(retention_days);
        let cutoff = retention_cutoff_ms(now_ms, clamped);
        let mut inbox = self.shared.inbox.lock();
        if inbox.shutdown {
            return rx;
        }
        inbox.index.retain_mut(|(_, doc)| {
            if doc.visited_ms < cutoff {
                return false;
            }
            doc.retention_days = doc.retention_days.min(clamped);
            doc.now_ms = doc.now_ms.max(now_ms);
            true
        });
        inbox.control.push_back(ControlOp::PruneExpired {
            retention_days: clamped,
            now_ms,
            reply: tx,
        });
        drop(inbox);
        self.shared.wake.notify_one();
        rx
    }

    pub fn flush(&self) {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut inbox = self.shared.inbox.lock();
        if inbox.shutdown {
            return;
        }
        let target_seq = inbox.next_seq;
        inbox.control.push_back(ControlOp::Flush {
            target_seq,
            reply: tx,
        });
        drop(inbox);
        self.shared.wake.notify_one();
        let _ = rx.recv();
    }

    pub fn wipe_and_stop(mut self) -> Result<()> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        {
            let mut inbox = self.shared.inbox.lock();
            inbox.index.clear();
            inbox.control.push_back(ControlOp::WipeAndStop(tx));
            inbox.shutdown = true;
        }
        self.shared.wake.notify_one();
        let outcome = rx.recv().unwrap_or(Ok(()));
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        outcome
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
            let flush_waiting_on_index = matches!(
                inbox.control.front(),
                Some(ControlOp::Flush { target_seq, .. })
                    if inbox.index.front().is_some_and(|(seq, _)| *seq < *target_seq)
            );
            if inbox.shutdown && inbox.control.is_empty() {
                None
            } else if flush_waiting_on_index {
                inbox.index.pop().map(|(_, doc)| Err(doc))
            } else if let Some(op) = inbox.control.pop_front() {
                Some(Ok(op))
            } else {
                inbox.index.pop().map(|(_, doc)| Err(doc))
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
                let _ = reply.try_send(store.search(&profile, &query, limit));
            }
            Some(Ok(ControlOp::PurgeSite { domain, reply })) => {
                let _ = reply.try_send(store.purge_site_all_profiles(&domain));
            }
            Some(Ok(ControlOp::PurgeUrls {
                profile,
                urls,
                reply,
            })) => {
                let _ = reply.try_send(store.purge_urls(&profile, &urls));
            }
            Some(Ok(ControlOp::PurgeRange {
                profile,
                since_ms,
                until_ms,
                reply,
            })) => {
                let _ = reply.try_send(store.purge_range(&profile, since_ms, until_ms));
            }
            Some(Ok(ControlOp::PurgeProfile { profile, reply })) => {
                let _ = reply.try_send(store.purge_profile(&profile));
            }
            Some(Ok(ControlOp::PruneExpired {
                retention_days,
                now_ms,
                reply,
            })) => {
                let _ = reply.try_send(store.prune_expired(retention_days, now_ms));
            }
            Some(Ok(ControlOp::Flush { reply, .. })) => {
                let _ = reply.try_send(());
            }
            Some(Ok(ControlOp::WipeAndStop(reply))) => {
                drop(store);
                let _ = reply.try_send(FullTextStore::wipe(&path));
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
