use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::MutexGuard;

use super::Manager;

const LOOK_FOR_A_QUIT: Duration = Duration::from_millis(50);

#[derive(Default)]
pub(super) struct Work {
    pending: AtomicUsize,
    pub(super) reads: Reads,
    #[cfg(test)]
    pub(super) gave_up_waiting: AtomicBool,
}

pub(super) struct WorkGuard(pub(super) Arc<Manager>);

impl WorkGuard {
    pub(super) fn enter(manager: &Arc<Manager>) -> Self {
        manager.work.pending.fetch_add(1, Ordering::AcqRel);
        WorkGuard(Arc::clone(manager))
    }
}

impl Drop for WorkGuard {
    fn drop(&mut self) {
        self.0.work.pending.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Default)]
pub(in super::super) struct Reads(Arc<AtomicUsize>);

pub(in super::super) struct Reading(Arc<AtomicUsize>);

impl Reads {
    pub(super) fn begin(&self) -> Reading {
        self.0.fetch_add(1, Ordering::AcqRel);
        Reading(Arc::clone(&self.0))
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Manager {
    pub fn settled(&self) -> bool {
        self.work.pending.load(Ordering::Acquire) == 0
    }

    pub(in super::super) fn begin_reading(&self) -> Reading {
        self.work.reads.begin()
    }

    pub(super) fn turn_unless_closing(&self) -> Option<MutexGuard<'_, ()>> {
        while !self.closing() {
            if let Some(turn) = self.lifecycle.try_lock_for(LOOK_FOR_A_QUIT) {
                return Some(turn);
            }
        }
        None
    }
}

#[cfg(test)]
impl Manager {
    pub(in super::super) fn reads_plugin_files(&self) -> bool {
        self.work.reads.0.load(Ordering::Acquire) != 0
    }

    pub(in super::super) fn open_watches(&self) -> Vec<Arc<AtomicUsize>> {
        let hot = self.hot.lock().as_ref().and_then(|hot| hot.watcher());
        let watchers = [self.folder_watcher(), hot].into_iter().flatten();
        watchers.map(|watcher| watcher.open_watches()).collect()
    }

    pub(in super::super) fn gave_up_waiting(&self) -> bool {
        self.work.gave_up_waiting.load(Ordering::Acquire)
    }

    pub(in super::super) fn watch_with(&self, watcher: Arc<crate::folder_watch::FolderWatcher>) {
        *self.folder_watch.lock() = Some(watcher);
    }
}
