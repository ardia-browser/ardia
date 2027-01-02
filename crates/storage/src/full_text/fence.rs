use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug, Default)]
pub struct Deletions(Arc<AtomicU64>);

#[derive(Clone, Debug)]
pub struct Unchanged {
    deletions: Deletions,
    seen: u64,
}

impl Deletions {
    pub fn note(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    #[must_use]
    pub fn since_now(&self) -> Unchanged {
        Unchanged {
            deletions: self.clone(),
            seen: self.0.load(Ordering::SeqCst),
        }
    }
}

impl Unchanged {
    #[must_use]
    pub const fn seen(&self) -> u64 {
        self.seen
    }

    #[must_use]
    pub fn holds(&self) -> bool {
        self.deletions.0.load(Ordering::SeqCst) == self.seen
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PurgeFence {
    issued: u64,
    applied: u64,
    policy: u64,
}

impl PurgeFence {
    pub fn issue(&mut self) -> u64 {
        self.issued = self.issued.saturating_add(1);
        self.issued
    }

    pub fn apply(&mut self, purge: u64) {
        self.applied = self.applied.max(purge.min(self.issued));
    }

    pub fn change_policy(&mut self) {
        self.policy = self.policy.saturating_add(1);
    }

    #[must_use]
    pub const fn settled(&self) -> bool {
        self.applied == self.issued
    }

    #[must_use]
    pub const fn answers(&self, started: &Self) -> bool {
        started.settled() && self.issued == started.issued && self.policy == started.policy
    }
}
