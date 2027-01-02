use super::*;

struct Waiter {
    after: u64,
    told: Box<dyn FnMut(bool) + Send>,
}

#[derive(Default)]
pub(super) struct SessionWaiters {
    started: u64,
    waiting: Vec<Waiter>,
}

impl SessionWaiters {
    pub(super) fn save_started(&mut self) {
        self.started += 1;
    }
}

impl Shared {
    pub(super) fn tell_session_waiters(&self, saved: bool) {
        let (mut due, waiting): (Vec<_>, Vec<_>) = {
            let waiters = &mut self.queue.lock().session_waiters;
            let started = waiters.started;
            std::mem::take(&mut waiters.waiting)
                .into_iter()
                .partition(|waiter| waiter.after <= started)
        };
        for waiter in &mut due {
            (waiter.told)(saved);
        }
        let mut queue = self.queue.lock();
        queue.session_waiters.waiting.extend(waiting);
        if !saved {
            queue.session_waiters.waiting.extend(due);
        }
    }
}

impl BrowserStore {
    pub fn when_session_saved(&self, mut told: impl FnMut(bool) + Send + 'static) {
        if !self.shared.persists {
            return told(true);
        }
        let mut queue = self.shared.queue.lock();
        if queue.abandoned || queue.stopped {
            return;
        }
        let after = match (queue.dirty.session, queue.saving) {
            (true, _) => queue.session_waiters.started + 1,
            (false, true) => queue.session_waiters.started,
            (false, false) => {
                drop(queue);
                return told(true);
            }
        };
        queue.flush_requested += u64::from(queue.dirty.session);
        queue.session_waiters.waiting.push(Waiter {
            after,
            told: Box::new(told),
        });
        drop(queue);
        self.shared.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::WindowKind;
    use std::sync::mpsc;

    const WAIT: Duration = Duration::from_secs(20);

    fn change(store: &BrowserStore) {
        store
            .dispatch(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: None,
                frame: None,
            })
            .unwrap();
    }

    fn watch(store: &BrowserStore) -> mpsc::Receiver<bool> {
        let (told, heard) = mpsc::channel();
        store.when_session_saved(move |saved| {
            let _ = told.send(saved);
        });
        heard
    }

    #[test]
    fn a_waiter_hears_only_about_a_save_that_holds_its_change() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) =
            BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
        assert_eq!(watch(&store).try_recv(), Ok(true));
        store.hold_saves();
        change(&store);
        let heard = watch(&store);
        assert!(heard.recv_timeout(Duration::from_millis(50)).is_err());
        store.release_saves();
        assert_eq!(heard.recv_timeout(WAIT), Ok(true));
        let windows = store.snapshot().windows.len();
        let (saved, _) =
            BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
        assert_eq!(saved.snapshot().windows.len(), windows);
        assert!(heard.recv_timeout(WAIT).is_err());
    }

    #[test]
    fn switching_profiles_during_a_save_keeps_both_snapshots_consistent() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let (store, _) = BrowserStore::open(data.clone(), LoadOptions::default()).unwrap();
        store.hold_saves();
        let window = store
            .dispatch(Action::OpenWindow {
                kind: WindowKind::Main,
                profile: None,
                url: Some("https://first.test/".into()),
                frame: None,
            })
            .unwrap()
            .window
            .unwrap();
        let first = store.snapshot().windows[&window].profile_id.clone();
        let second = store
            .dispatch(Action::CreateProfile {
                name: "Work".into(),
                color: None,
                icon: None,
            })
            .unwrap()
            .profile
            .unwrap();
        let (reached, resume) = fence_tests::pause_next_daily_backup_in(dir.path());
        store.flush_soon();
        store.release_saves();
        reached.recv_timeout(WAIT).unwrap();
        store
            .dispatch(Action::SwitchProfile {
                window: window.clone(),
                profile: second.clone(),
            })
            .unwrap();
        let heard = watch(&store);
        resume.send(()).unwrap();
        assert_eq!(heard.recv_timeout(WAIT), Ok(true));
        drop(store);

        let read = || session::load(&data, LoadOptions::default(), now_ms(), |d| (d, 0));
        let saved = read();
        assert_eq!(saved.report.source, session::SessionSource::Primary);
        assert_eq!(saved.value.windows[&window].profile_id, second);
        data.write_atomic(session::SESSION, b"{").unwrap();
        let backup = read();
        assert!(matches!(
            backup.report.source,
            session::SessionSource::Backup { .. }
        ));
        assert_eq!(backup.value.windows[&window].profile_id, first);
        for snapshot in [saved, backup] {
            let tab = snapshot
                .value
                .tabs
                .values()
                .find(|t| t.url == "https://first.test/")
                .unwrap();
            assert_eq!(tab.profile_id, first);
            assert_eq!(tab.window_id, window);
        }
    }

    #[test]
    fn a_failed_save_is_heard_and_the_waiter_stays_until_one_works() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) =
            BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
        change(&store);
        assert!(store.flush(WAIT));
        let session = dir.path().join(crate::persistence::session::SESSION);
        std::fs::remove_file(&session).unwrap();
        std::fs::create_dir_all(session.join("in the way")).unwrap();
        change(&store);
        let heard = watch(&store);
        assert_eq!(heard.recv_timeout(WAIT), Ok(false));
        std::fs::remove_dir_all(&session).unwrap();
        store.flush_soon();
        let last = std::iter::from_fn(|| heard.recv_timeout(WAIT).ok()).last();
        assert_eq!(last, Some(true));
    }

    #[test]
    fn a_waiter_hears_that_the_session_is_saved_when_only_its_daily_backup_failed() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        let fence = Arc::clone(data.fence());
        let (store, _) = BrowserStore::open(data, LoadOptions::default()).unwrap();
        let (reached, resume) = fence_tests::pause_next_daily_backup_in(dir.path());
        store.hold_saves();
        change(&store);
        let heard = watch(&store);
        store.release_saves();
        reached.recv_timeout(WAIT).unwrap();
        assert!(heard.try_recv().is_err());
        assert!(fence.close(WAIT));
        resume.send(()).unwrap();
        assert_eq!(heard.recv_timeout(WAIT), Ok(true));
        assert!(store.has_unsaved_changes(), "the backup is tried again");
        let (saved, _) =
            BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
        assert_eq!(
            saved.snapshot().windows.len(),
            store.snapshot().windows.len()
        );
    }

    #[test]
    fn holding_saves_waits_for_the_one_that_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) =
            BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
        let (reached, resume) = fence_tests::pause_next_daily_backup_in(dir.path());
        change(&store);
        store.flush_soon();
        reached.recv_timeout(WAIT).unwrap();
        std::thread::scope(|scope| {
            let holding = scope.spawn(|| {
                store.hold_saves();
                store.shared.queue.lock().saving
            });
            let limit = Instant::now() + WAIT;
            while store.persister.as_ref().unwrap().waits_now() == 0 {
                assert!(
                    Instant::now() < limit && !holding.is_finished(),
                    "the running save was not waited for"
                );
                std::thread::yield_now();
            }
            resume.send(()).unwrap();
            assert!(!holding.join().unwrap(), "a save was still running");
        });
        let saves = store.saves();
        change(&store);
        store.flush_soon();
        assert_eq!(store.saves(), saves);
        store.release_saves();
        assert!(store.flush(WAIT));
        assert!(store.saves() > saves);
    }

    #[test]
    fn an_abandoned_store_never_says_saved() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) =
            BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default()).unwrap();
        store.hold_saves();
        change(&store);
        let before = watch(&store);
        assert!(store.abandon_unsaved(WAIT));
        assert!(before.recv_timeout(WAIT).is_err());
        assert!(watch(&store).recv_timeout(WAIT).is_err());
    }
}
