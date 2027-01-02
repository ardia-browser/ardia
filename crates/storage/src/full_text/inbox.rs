use std::collections::VecDeque;
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use browsing::history_index::{FullTextHit, IndexStats};
use rusqlite::InterruptHandle;

use super::worker::{Reply, SearchRequest};
use super::{BoundedQueue, IndexPolicy, OwnedIndexDocument, Purge, PurgeFence};
use crate::error::StorageError;

const BATCH_DOCUMENTS: usize = 32;
const FIRST_RETRY_WAIT: Duration = Duration::from_secs(5);
const MOST_RETRIES: u32 = 5;

pub(super) enum Read {
    Search(SearchRequest, Box<dyn Reply<Vec<FullTextHit>>>),
    Stats(Box<dyn Reply<IndexStats>>),
}

impl Read {
    pub(super) fn abandoned(&self) -> bool {
        match self {
            Self::Search(_, reply) => reply.abandoned(),
            Self::Stats(reply) => reply.abandoned(),
        }
    }

    pub(super) fn fail(self, error: StorageError) {
        match self {
            Self::Search(_, reply) => reply.answer(Err(error)),
            Self::Stats(reply) => reply.answer(Err(error)),
        }
    }
}

pub(super) enum Write {
    Purge(u64, Purge, Box<dyn Reply<usize>>),
    Enforce,
    Flush(u64, SyncSender<()>),
}

#[derive(Default)]
pub(super) struct Unwritten {
    pub(super) docs: Vec<OwnedIndexDocument>,
    pub(super) tries: u32,
    pub(super) at: Option<Instant>,
}

impl Unwritten {
    pub(super) fn due(&self) -> bool {
        !self.docs.is_empty() && self.at.is_none_or(|at| at <= Instant::now())
    }
}

pub(super) struct Inbox {
    pub(super) index: BoundedQueue<(u64, OwnedIndexDocument)>,
    pub(super) unwritten: Unwritten,
    pub(super) writes: VecDeque<Write>,
    pub(super) reads: VecDeque<Read>,
    pub(super) next_seq: u64,
    pub(super) fence: PurgeFence,
    pub(super) policy: IndexPolicy,
    pub(super) reclaim: bool,
    pub(super) shutdown: bool,
    pub(super) interrupts: Vec<InterruptHandle>,
    pub(super) searching: bool,
}

impl Inbox {
    pub(super) fn hold(&mut self, mut batch: Vec<OwnedIndexDocument>, error: &StorageError) {
        for write in &self.writes {
            if let Write::Purge(_, purge, _) = write {
                let covered = purge.covering();
                batch.retain(|doc| !covered(doc));
            }
        }
        batch.retain(|doc| {
            self.policy.admits(&doc.url, doc.source.as_deref())
                && !self.index.iter().any(|(_, newer)| newer.replaces(doc))
        });
        let tries = self.unwritten.tries + 1;
        if self.shutdown || batch.is_empty() {
            self.unwritten = Unwritten::default();
            return;
        }
        let Some(wait) = retry_wait(tries) else {
            log::warn!(
                "the history index gave up on {} pages: {error}",
                batch.len()
            );
            self.unwritten = Unwritten::default();
            return;
        };
        self.unwritten = Unwritten {
            docs: batch,
            tries,
            at: Instant::now().checked_add(wait),
        };
    }

    pub(super) fn next_batch(&mut self) -> Option<Vec<OwnedIndexDocument>> {
        if self.unwritten.due() {
            return Some(std::mem::take(&mut self.unwritten.docs));
        }
        if !self.unwritten.docs.is_empty() || self.index.is_empty() {
            return None;
        }
        let until = match self.writes.front() {
            Some(Write::Flush(target, _)) => *target,
            _ => u64::MAX,
        };
        let mut batch = Vec::new();
        while batch.len() < BATCH_DOCUMENTS
            && self.index.front().is_some_and(|(seq, _)| *seq < until)
            && let Some((_, doc)) = self.index.pop()
        {
            batch.push(doc);
        }
        Some(batch)
    }

    pub(super) fn flush_waits(&self) -> bool {
        let Some(Write::Flush(target, _)) = self.writes.front() else {
            return false;
        };
        let queued = self.index.front().is_some_and(|(seq, _)| seq < target);
        self.unwritten.due() || (queued && self.unwritten.docs.is_empty())
    }
}

pub(super) fn retry_wait(tries: u32) -> Option<Duration> {
    (1..=MOST_RETRIES)
        .contains(&tries)
        .then(|| FIRST_RETRY_WAIT * 2u32.pow(tries - 1))
}
