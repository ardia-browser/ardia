use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::commits::{Live, Step};
use crate::store::CommitError;
use crate::{Clock, Inner, QUIT_WAIT, SyncEngine, note_session_writes};

impl SyncEngine {
    pub fn shutdown(&self) -> bool {
        self.shutdown_within(QUIT_WAIT)
    }

    pub fn shutdown_within(&self, wait: Duration) -> bool {
        self.shutdown_by(Instant::now() + wait).succeeded
    }

    pub fn shutdown_by(&self, deadline: Instant) -> ardia_state::settled::Settled {
        self.folder_patience.quit_by(deadline);
        self.quitting.store(true, Ordering::Release);
        let mut settled = true;
        let mut committed = true;
        {
            let mut schedule = self.schedule.lock();
            schedule.stop = true;
            self.wake.notify_all();
            while schedule.running && Instant::now() < deadline {
                self.wake.wait_until(&mut schedule, deadline);
            }
            settled &= !schedule.running;
        }
        while (self.setting_edits_underway() || self.stopping.load(Ordering::Acquire))
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        settled &= self.setting_edits_ended() && !self.stopping.load(Ordering::Acquire);
        let inner = self
            .inner
            .try_lock_for(deadline.saturating_duration_since(Instant::now()));
        let inner_taken = inner.is_some();
        if let Some(mut inner) = inner {
            let Inner {
                doc,
                scopes,
                writer,
                clock,
                ..
            } = &mut *inner;
            note_session_writes(&mut doc.lock(), scopes, writer);
            let step = Step {
                deltas: scopes.keys().cloned().collect(),
                clock: clock.as_ref().map(Clock::last),
                ..Step::default()
            };
            let saved = writer.commit(doc, scopes, Live::None, step);
            let mut saved_before = self.saved_at_quit.lock();
            match saved {
                Ok(_) => *saved_before = settled.then(|| doc.lock().clone()),
                Err(CommitError::Closed) if saved_before.as_ref() == Some(&*doc.lock()) => {}
                Err(problem) => {
                    log::warn!("[sync] couldn't save sync's state at quit: {problem}");
                    committed = false;
                }
            }
        }
        settled &= inner_taken;
        if let Some(store) = &self.store {
            match store.try_lock_for(deadline.saturating_duration_since(Instant::now())) {
                Some(mut store) => store.close(),
                None => {
                    log::warn!("[sync] sync's state was busy at quit, so it wasn't closed");
                    settled = false;
                }
            }
        }
        ardia_state::settled::Settled::of(settled, committed)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ardia_state::settled::Settled;

    use crate::crash_tests::FaultFs;
    use crate::tests::{Mac, mac_with_fs, tmp};

    use super::*;

    const GIVE_UP: Duration = Duration::from_secs(60);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Between {
        Nothing,
        AChange,
    }

    fn change(m: &Mac, history: bool) {
        let mut doc = m.engine.doc.lock();
        doc.types.insert("history".into(), history);
    }

    fn stop(m: &Mac) -> Settled {
        m.engine.shutdown_by(Instant::now() + GIVE_UP)
    }

    #[test]
    fn a_later_stop_reports_a_failed_save_only_if_one_failed_or_was_missed() {
        for sync_on in [false, true] {
            for disk_fails in [false, true] {
                for between in [Between::Nothing, Between::AChange] {
                    let case = format!("sync {sync_on}, disk fails {disk_fails}, {between:?}");
                    let (folder, disk) = (tmp(), Arc::new(FaultFs::default()));
                    let m = mac_with_fs("Quits", disk.clone());
                    if sync_on {
                        m.turn_on_dir(folder.path());
                        m.cycles(1);
                    }
                    change(&m, false);
                    disk.fail(disk_fails);
                    let first = stop(&m);
                    disk.fail(false);
                    assert_eq!(first, Settled::of(true, !disk_fails), "{case}");
                    if between == Between::AChange {
                        change(&m, true);
                    }
                    let nothing_missed = !disk_fails && between == Between::Nothing;
                    for _ in 0..2 {
                        assert_eq!(stop(&m), Settled::of(true, nothing_missed), "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_stop_after_one_that_ran_out_of_time_still_reports_the_missed_save() {
        let m = mac_with_fs("Quits", Arc::new(FaultFs::default()));
        change(&m, false);
        let busy = m.engine.inner.lock();
        assert!(!m.engine.shutdown_by(Instant::now()).finished);
        drop(busy);
        assert_eq!(stop(&m), Settled::of(true, false));
    }
}
