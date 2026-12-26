use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::{Mutex, MutexGuard};

use super::Manager;

const LOOK_FOR_A_QUIT: Duration = Duration::from_millis(50);

#[derive(Default)]
pub(super) struct Work {
    pending: AtomicUsize,
    pub(super) reads: Reads,
    pub(super) folders: Folders,
    #[cfg(test)]
    pub(super) gave_up_waiting: AtomicBool,
    #[cfg(test)]
    before_waiting: parking_lot::Mutex<Option<Box<dyn FnOnce() + Send>>>,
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

const LONGEST_READ: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Folders {
    turn: Mutex<()>,
    #[cfg(test)]
    waited: AtomicUsize,
}

impl Folders {
    pub fn read<T>(&self, read: impl FnOnce() -> T) -> T {
        let _turn = self.turn.lock();
        read()
    }

    pub fn replace(&self) -> Option<MutexGuard<'_, ()>> {
        let free = self.turn.try_lock();
        if free.is_some() {
            return free;
        }
        #[cfg(test)]
        self.waited.fetch_add(1, Ordering::AcqRel);
        self.turn.try_lock_for(LONGEST_READ)
    }

    #[cfg(test)]
    pub fn waited(&self) -> usize {
        self.waited.load(Ordering::Acquire)
    }
}

impl Manager {
    pub fn settled(&self) -> bool {
        self.work.pending.load(Ordering::Acquire) == 0
    }

    pub(in super::super) fn folders(&self) -> &Folders {
        &self.work.folders
    }

    pub(in super::super) fn begin_reading(&self) -> Reading {
        self.work.reads.begin()
    }

    pub(super) fn turn_unless_closing(&self) -> Option<MutexGuard<'_, ()>> {
        while !self.closing() {
            #[cfg(test)]
            self.run_before_waiting();
            if let Some(turn) = self.lifecycle.try_lock_for(LOOK_FOR_A_QUIT) {
                return (!self.closing()).then_some(turn);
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

    pub(in super::super) fn before_waiting(&self, step: impl FnOnce() + Send + 'static) {
        *self.work.before_waiting.lock() = Some(Box::new(step));
    }

    fn run_before_waiting(&self) {
        let step = self.work.before_waiting.lock().take();
        if let Some(step) = step {
            step();
        }
    }

    pub(in super::super) fn gave_up_waiting(&self) -> bool {
        self.work.gave_up_waiting.load(Ordering::Acquire)
    }

    pub(in super::super) fn watch_with(&self, watcher: Arc<crate::folder_watch::FolderWatcher>) {
        *self.folder_watch.lock() = Some(watcher);
    }
}
