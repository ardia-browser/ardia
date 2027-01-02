use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use browsing::history_index::{FullTextHit, IndexStats, ParsedQuery};
use crypto::KEY_BYTES;
use parking_lot::{Condvar, Mutex, MutexGuard};
use zeroize::Zeroizing;

use super::inbox::{Inbox, Read, Unwritten, Write};
use super::{
    BoundedQueue, Deletions, FullTextStore, IndexPolicy, OwnedIndexDocument, Purge, PurgeFence,
    Unchanged,
};
use crate::error::{Result, StorageError};
use crate::{platform, schema};

const SHORTEST_CLEANUP_WAIT: Duration = Duration::from_secs(60 * 60);
const LONGEST_CLEANUP_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;
pub type Watcher = Arc<dyn Fn(Change) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Stored,
    Removed,
}

pub trait Reply<T>: Send + 'static {
    fn abandoned(&self) -> bool {
        false
    }

    fn answer(self: Box<Self>, result: Result<T>);
}

impl<T: Send + 'static> Reply<T> for SyncSender<Result<T>> {
    fn answer(self: Box<Self>, result: Result<T>) {
        let _ = self.try_send(result);
    }
}

pub struct SearchRequest {
    pub profile: String,
    pub query: ParsedQuery,
    pub limit: usize,
}

enum Step {
    Write(Write),
    Index(Vec<OwnedIndexDocument>),
    Reclaim,
    Stop,
}

struct Shared {
    path: PathBuf,
    key: Zeroizing<[u8; KEY_BYTES]>,
    clock: Clock,
    watcher: Watcher,
    inbox: Mutex<Inbox>,
    written: Condvar,
    readable: Condvar,
    delivering: Mutex<()>,
    reader: Mutex<Option<FullTextStore>>,
}

pub struct FullTextWorker {
    shared: Arc<Shared>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

fn open_or_rebuild(shared: &Shared) -> Result<FullTextStore> {
    match FullTextStore::open(&shared.path, &shared.key) {
        Err(error) if beyond_repair(&error) => {
            FullTextStore::wipe(&shared.path)?;
            FullTextStore::open(&shared.path, &shared.key)
        }
        opened => opened,
    }
}

fn beyond_repair(error: &StorageError) -> bool {
    matches!(error, StorageError::Crypto) || schema::corrupt(error)
}

impl FullTextWorker {
    pub fn spawn(
        path: PathBuf,
        master_key: &[u8; KEY_BYTES],
        capacity: usize,
        policy: IndexPolicy,
        clock: Clock,
        watcher: Watcher,
    ) -> Result<Self> {
        let shared = Arc::new(Shared {
            path,
            key: Zeroizing::new(*master_key),
            clock,
            watcher,
            inbox: Mutex::new(Inbox {
                index: BoundedQueue::new(capacity),
                unwritten: Unwritten::default(),
                writes: VecDeque::from([Write::Enforce]),
                reads: VecDeque::new(),
                next_seq: 0,
                fence: PurgeFence::default(),
                policy,
                reclaim: false,
                shutdown: false,
                interrupts: Vec::new(),
                searching: false,
            }),
            written: Condvar::new(),
            readable: Condvar::new(),
            delivering: Mutex::new(()),
            reader: Mutex::new(None),
        });
        let store = open_or_rebuild(&shared)?;
        let writer = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("ardia-history-index".to_owned())
            .spawn(move || write_loop(&writer, store))
            .map_err(|e| StorageError::io("ardia-history-index", e))?;
        Ok(Self {
            shared,
            threads: Mutex::new(vec![thread]),
        })
    }

    fn open_inbox(&self) -> Option<MutexGuard<'_, Inbox>> {
        Some(self.shared.inbox.lock()).filter(|inbox| !inbox.shutdown)
    }

    pub fn try_index(&self, doc: OwnedIndexDocument) -> bool {
        self.try_index_all(vec![doc], &Deletions::default().since_now())
    }

    pub fn try_index_all(&self, docs: Vec<OwnedIndexDocument>, still_wanted: &Unchanged) -> bool {
        let Some(mut inbox) = self.open_inbox() else {
            return false;
        };
        if !still_wanted.holds() {
            return true;
        }
        let mut kept = true;
        for doc in docs {
            kept &= Self::queue(&mut inbox, doc);
        }
        self.shared.written.notify_one();
        kept
    }

    fn queue(inbox: &mut Inbox, doc: OwnedIndexDocument) -> bool {
        inbox.index.retain(|(_, waiting)| !doc.replaces(waiting));
        inbox
            .unwritten
            .docs
            .retain(|waiting| !doc.replaces(waiting));
        let seq = inbox.next_seq;
        let queued = inbox.index.try_push((seq, doc));
        if queued {
            inbox.next_seq = seq.saturating_add(1);
        }
        queued
    }

    fn read(&self, read: Read) {
        let Some(mut inbox) = self.open_inbox() else {
            read.fail(StorageError::WriterStopped("history index".to_owned()));
            return;
        };
        if !inbox.searching {
            let reader = Arc::clone(&self.shared);
            match std::thread::Builder::new()
                .name("ardia-history-search".to_owned())
                .spawn(move || read_loop(&reader))
            {
                Ok(thread) => {
                    inbox.searching = true;
                    self.threads.lock().push(thread);
                }
                Err(error) => {
                    drop(inbox);
                    read.fail(StorageError::io("ardia-history-search", error));
                    return;
                }
            }
        }
        inbox.reads.retain(|waiting| !waiting.abandoned());
        inbox.reads.push_back(read);
        self.shared.readable.notify_all();
    }

    pub fn search(&self, request: SearchRequest, reply: impl Reply<Vec<FullTextHit>>) {
        self.read(Read::Search(request, Box::new(reply)));
    }

    pub fn stats(&self, reply: impl Reply<IndexStats>) {
        self.read(Read::Stats(Box::new(reply)));
    }

    pub fn purge(&self, purge: Purge, reply: impl Reply<usize>) {
        let Some(mut inbox) = self.open_inbox() else {
            Box::new(reply).answer(Err(StorageError::WriterStopped("history index".to_owned())));
            return;
        };
        {
            let covered = purge.covering();
            inbox.index.retain(|(_, doc)| !covered(doc));
            inbox.unwritten.docs.retain(|doc| !covered(doc));
        }
        let number = inbox.fence.issue();
        inbox
            .writes
            .push_back(Write::Purge(number, purge, Box::new(reply)));
        self.shared.written.notify_one();
    }

    pub fn set_policy(&self, policy: IndexPolicy) {
        let Some(mut inbox) = self.open_inbox() else {
            return;
        };
        inbox
            .index
            .retain(|(_, doc)| policy.admits(&doc.url, doc.source.as_deref()));
        inbox
            .unwritten
            .docs
            .retain(|doc| policy.admits(&doc.url, doc.source.as_deref()));
        inbox.policy = policy;
        inbox.fence.change_policy();
        inbox.writes.push_back(Write::Enforce);
        self.shared.written.notify_one();
    }

    pub fn clean_up(&self) {
        if let Some(mut inbox) = self.open_inbox() {
            inbox.writes.push_back(Write::Enforce);
            self.shared.written.notify_one();
        }
    }

    pub fn flush(&self) {
        if let Some(flushed) = self.start_flush() {
            let _ = flushed.recv();
        }
    }

    pub fn flush_by(&self, deadline: Instant) -> bool {
        let left = deadline.saturating_duration_since(Instant::now());
        self.start_flush()
            .is_none_or(|flushed| flushed.recv_timeout(left).is_ok())
    }

    fn start_flush(&self) -> Option<Receiver<()>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut inbox = self.open_inbox()?;
        let target = inbox.next_seq;
        inbox.unwritten.at = None;
        inbox.writes.push_back(Write::Flush(target, tx));
        self.shared.written.notify_one();
        Some(rx)
    }

    fn signal_stop(&self) {
        let mut inbox = self.shared.inbox.lock();
        inbox.shutdown = true;
        inbox.index.clear();
        inbox.unwritten = Unwritten::default();
        inbox.writes.clear();
        inbox.reads.clear();
        for handle in &inbox.interrupts {
            handle.interrupt();
        }
        self.shared.written.notify_all();
        self.shared.readable.notify_all();
    }

    pub fn stop(&self) {
        self.signal_stop();
        let threads = std::mem::take(&mut *self.threads.lock());
        for thread in threads {
            let _ = thread.join();
        }
        self.shared.reader.lock().take();
    }

    pub fn wipe_and_stop(&self) -> Result<()> {
        self.stop();
        FullTextStore::wipe(&self.shared.path)
    }
}

impl Drop for FullTextWorker {
    fn drop(&mut self) {
        self.signal_stop();
    }
}

#[must_use]
pub fn cleanup_wait(oldest_ms: Option<i64>, policy: &IndexPolicy, now_ms: i64) -> Option<Duration> {
    let cutoff = policy.cutoff_ms(now_ms);
    let oldest = oldest_ms.filter(|_| cutoff > i64::MIN)?;
    let left = u64::try_from(oldest.saturating_sub(cutoff)).unwrap_or(0);
    Some(Duration::from_millis(left).clamp(SHORTEST_CLEANUP_WAIT, LONGEST_CLEANUP_WAIT))
}

#[must_use]
pub fn next_cleanup(
    planned: Option<Instant>,
    cleaned: bool,
    wait: Option<Duration>,
    now: Instant,
) -> Option<Instant> {
    let fresh = wait.and_then(|wait| now.checked_add(wait));
    match planned.filter(|_| !cleaned) {
        Some(planned) => Some(fresh.map_or(planned, |fresh| fresh.min(planned))),
        None => fresh,
    }
}

fn next_step(shared: &Shared, cleanup_at: Option<Instant>) -> Step {
    let mut inbox = shared.inbox.lock();
    loop {
        if inbox.shutdown {
            return Step::Stop;
        }
        if cleanup_at.is_some_and(|at| at <= Instant::now()) {
            return Step::Write(Write::Enforce);
        }
        if !inbox.flush_waits()
            && let Some(write) = inbox.writes.pop_front()
        {
            return Step::Write(write);
        }
        if let Some(batch) = inbox.next_batch() {
            return Step::Index(batch);
        }
        if std::mem::take(&mut inbox.reclaim) {
            return Step::Reclaim;
        }
        let retry_at = inbox
            .unwritten
            .at
            .filter(|_| !inbox.unwritten.docs.is_empty());
        match cleanup_at.into_iter().chain(retry_at).min() {
            Some(at) => {
                let _ = shared.written.wait_until(&mut inbox, at);
            }
            None => shared.written.wait(&mut inbox),
        }
    }
}

fn rebuild(shared: &Shared, store: &mut Option<FullTextStore>) -> Result<()> {
    let mut reader = shared.reader.lock();
    shared.inbox.lock().interrupts.clear();
    *store = None;
    *reader = None;
    FullTextStore::wipe(&shared.path)?;
    *store = Some(FullTextStore::open(&shared.path, &shared.key)?);
    Ok(())
}

fn run_purge(shared: &Shared, store: &mut Option<FullTextStore>, purge: &Purge) -> Result<usize> {
    if *purge == Purge::Everything {
        let pages = store
            .as_ref()
            .map_or(Ok(0), FullTextStore::document_count)
            .unwrap_or(0);
        return rebuild(shared, store).map(|()| pages);
    }
    let open = store
        .as_mut()
        .ok_or_else(|| StorageError::WriterStopped("history index".to_owned()))?;
    match purge {
        Purge::Everything => Ok(0),
        Purge::Site { profile, domain } => open.purge_site(profile.as_deref(), domain),
        Purge::Urls {
            profile,
            urls,
            since_ms,
        } => open.purge_urls(profile, urls, *since_ms),
        Purge::Range {
            profile,
            since_ms,
            until_ms,
        } => open.purge_range(profile.as_deref(), *since_ms, *until_ms),
        Purge::Profile(profile) => open.purge_profile(profile),
    }
}

fn write_loop(shared: &Shared, store: FullTextStore) {
    let _ = platform::lower_current_thread();
    let mut store = Some(store);
    let mut cleanup_at = None;
    loop {
        if let Some(open) = &store {
            let mut inbox = shared.inbox.lock();
            if inbox.interrupts.is_empty() {
                inbox.interrupts.push(open.interrupt_handle());
            }
        }
        let step = next_step(shared, cleanup_at);
        let now = (shared.clock)();
        let policy = shared.inbox.lock().policy.clone();
        let cleaned = matches!(step, Step::Write(Write::Enforce));
        let broken = match step {
            Step::Stop => break,
            Step::Write(Write::Flush(_, reply)) => {
                let _ = reply.try_send(());
                continue;
            }
            Step::Write(Write::Purge(number, purge, reply)) => {
                let mut result = run_purge(shared, &mut store, &purge);
                if result.as_ref().is_err_and(beyond_repair) {
                    result = rebuild(shared, &mut store).map(|()| 0);
                }
                let mut inbox = shared.inbox.lock();
                inbox.fence.apply(number);
                inbox.reclaim |= result.as_ref().is_ok_and(|removed| *removed > 0);
                shared.readable.notify_all();
                drop(inbox);
                drop(shared.delivering.lock());
                reply.answer(result);
                false
            }
            Step::Write(Write::Enforce) => {
                let stopped = || shared.inbox.lock().shutdown;
                let removed = store
                    .as_mut()
                    .map_or(Ok(0), |open| open.enforce(&policy, now, &stopped));
                shared.inbox.lock().reclaim |= removed.as_ref().is_ok_and(|n| *n > 0);
                let broken = removed.as_ref().is_err_and(beyond_repair);
                if removed.as_ref().is_ok_and(|n| *n > 0) {
                    (shared.watcher)(Change::Removed);
                }
                broken
            }
            Step::Index(batch) => {
                let written = store
                    .as_mut()
                    .ok_or_else(|| StorageError::WriterStopped("history index".to_owned()))
                    .and_then(|open| {
                        let docs = batch.iter().map(OwnedIndexDocument::borrowed);
                        open.upsert_all(docs, &policy, now)
                    });
                let mut inbox = shared.inbox.lock();
                match &written {
                    Ok(()) => inbox.unwritten = Unwritten::default(),
                    Err(error) => inbox.hold(batch, error),
                }
                drop(inbox);
                if written.is_ok() {
                    (shared.watcher)(Change::Stored);
                }
                written.is_err_and(|error| beyond_repair(&error))
            }
            Step::Reclaim => store
                .as_ref()
                .is_some_and(|open| open.reclaim().is_err_and(|error| beyond_repair(&error))),
        };
        if store.is_none() || broken {
            let _ = rebuild(shared, &mut store);
        }
        let wait = store
            .as_ref()
            .and_then(|open| cleanup_wait(open.oldest_visit().ok().flatten(), &policy, now));
        cleanup_at = next_cleanup(cleanup_at, cleaned, wait, Instant::now());
    }
}

fn read_loop(shared: &Shared) {
    loop {
        let (read, started, policy) = {
            let mut inbox = shared.inbox.lock();
            loop {
                if inbox.shutdown {
                    return;
                }
                if inbox.fence.settled()
                    && let Some(read) = inbox.reads.pop_front()
                {
                    break (read, inbox.fence, inbox.policy.clone());
                }
                shared.readable.wait(&mut inbox);
            }
        };
        if read.abandoned() {
            continue;
        }
        answer(shared, read, &started, &policy);
    }
}

fn answer(shared: &Shared, read: Read, started: &PurgeFence, policy: &IndexPolicy) {
    let mut reader = shared.reader.lock();
    if reader.is_none() {
        match FullTextStore::open_reader(&shared.path, &shared.key) {
            Ok(opened) => *reader = Some(opened),
            Err(error) => {
                drop(reader);
                read.fail(error);
                return;
            }
        }
    }
    let Some(store) = reader.as_ref() else {
        return;
    };
    match read {
        Read::Stats(reply) => {
            let stats = store.stats();
            drop(reader);
            reply.answer(stats);
        }
        Read::Search(request, reply) => {
            let cancelled = || reply.abandoned() || shared.inbox.lock().shutdown;
            let result = store.search(
                &request.profile,
                &request.query,
                request.limit,
                policy,
                (shared.clock)(),
                &cancelled,
            );
            drop(reader);
            let _delivering = shared.delivering.lock();
            let mut inbox = shared.inbox.lock();
            if inbox.fence.answers(started) {
                drop(inbox);
                reply.answer(result);
            } else {
                inbox.reads.push_front(Read::Search(request, reply));
            }
        }
    }
}
