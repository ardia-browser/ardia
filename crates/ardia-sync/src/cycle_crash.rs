use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ardia_state::sync_api::SyncState;
use ardia_state::sync_engine::scope::TransportError;

use crate::commits::Writer;
use crate::store::OpenError;
use crate::{Inner, SyncEngine};

const CYCLE_CRASHED: &str = "Sync ran into an unexpected problem. Ardia tries again by itself.";

pub(crate) struct Claimed<'a>(&'a AtomicBool);

impl<'a> Claimed<'a> {
    pub(crate) fn of(flag: &'a AtomicBool) -> Option<Self> {
        if flag.swap(true, Ordering::AcqRel) {
            return None;
        }
        Some(Claimed(flag))
    }
}

impl Drop for Claimed<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl SyncEngine {
    pub(crate) fn cycle(&self, retiring: bool, force_passwords: bool) {
        let ran = catch_unwind(AssertUnwindSafe(|| {
            self.cycle_once(retiring, force_passwords);
        }));
        if ran.is_ok() {
            return;
        }
        log::error!("[sync] a sync crashed; the next one goes on");
        let shown = catch_unwind(AssertUnwindSafe(|| {
            if self.enabled() && self.status().state != SyncState::Locked {
                self.publish_status(SyncState::Stalled, Some(CYCLE_CRASHED.to_owned()), None);
            }
        }));
        if shown.is_err() {
            log::error!("[sync] showing the crashed sync crashed too");
        }
    }

    pub(crate) fn undone_if_it_crashes<T>(
        inner: &mut Inner,
        work: impl FnOnce(&mut Inner) -> Result<T, TransportError>,
    ) -> Result<T, TransportError> {
        if let Some(problem) = inner.writer.problem() {
            return Err(TransportError::Failed(problem));
        }
        catch_unwind(AssertUnwindSafe(|| work(inner))).unwrap_or_else(|_| {
            log::error!("[sync] a sync crashed; it goes back to the last saved state");
            inner.writer.take_broken();
            let back = catch_unwind(AssertUnwindSafe(|| SyncEngine::go_back_to_head(inner)));
            if !back.unwrap_or(false) {
                log::error!("[sync] the last saved state couldn't be loaded after a crash");
                SyncEngine::save_nothing_more(inner);
            }
            let problem = inner.writer.problem();
            Err(TransportError::Failed(
                problem.unwrap_or_else(|| CYCLE_CRASHED.to_owned()),
            ))
        })
    }

    pub(crate) fn save_nothing_more(inner: &mut Inner) {
        if inner.writer.deferred() {
            return;
        }
        let problem = OpenError::Io("it couldn't be loaded again after a crash".to_owned());
        let outside = Arc::clone(inner.writer.outside());
        inner.writer = Writer::new(Err(problem), outside, None);
    }
}
