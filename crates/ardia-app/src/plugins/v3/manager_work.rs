use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::Manager;

pub(super) struct WorkGuard(pub(super) Arc<Manager>);

impl WorkGuard {
    pub(super) fn enter(manager: &Arc<Manager>) -> Self {
        manager.pending_work.fetch_add(1, Ordering::AcqRel);
        WorkGuard(Arc::clone(manager))
    }
}

impl Drop for WorkGuard {
    fn drop(&mut self) {
        self.0.pending_work.fetch_sub(1, Ordering::AcqRel);
    }
}
