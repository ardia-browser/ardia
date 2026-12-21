use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Result, ensure};
use ardia_state::settled::Settled;
use ardia_state::{DataDir, ProfileId};
use parking_lot::{Condvar, Mutex};

use super::Entry;
use super::model::{Picture, Preferences, Selection};

const LIMIT: usize = 3 * 1024 * 1024 + 4096;

#[derive(Default)]
pub struct Wallpapers {
    dir: Option<DataDir>,
    pub(super) entries: Mutex<HashMap<ProfileId, Entry>>,
    io: Mutex<()>,
    writes: Mutex<Writes>,
    settled: Condvar,
}

#[derive(Default)]
struct Writes {
    running: usize,
    failed: bool,
}

pub(super) struct Write {
    store: Arc<Wallpapers>,
    failed: bool,
}

impl Write {
    pub(super) fn done(mut self, ok: bool) {
        self.failed = !ok;
    }
}

impl Drop for Write {
    fn drop(&mut self) {
        let mut writes = self.store.writes.lock();
        writes.running -= 1;
        writes.failed |= self.failed;
        self.store.settled.notify_all();
    }
}

fn filename(profile: &ProfileId) -> String {
    let mut name = String::from("wallpaper-v1-");
    for byte in profile.as_str().bytes() {
        use std::fmt::Write;
        let _ = write!(name, "{byte:02x}");
    }
    name
}

impl Wallpapers {
    pub fn new(root: Option<&Path>) -> Self {
        Self {
            dir: root.map(DataDir::new),
            ..Self::default()
        }
    }

    pub(super) fn persistent(&self) -> bool {
        self.dir.is_some()
    }

    pub(super) fn begin_write(self: &Arc<Self>) -> Write {
        self.writes.lock().running += 1;
        Write {
            store: self.clone(),
            failed: true,
        }
    }

    pub fn saved_by(&self, deadline: Instant) -> Settled {
        let mut writes = self.writes.lock();
        while writes.running > 0 {
            if self.settled.wait_until(&mut writes, deadline).timed_out() {
                break;
            }
        }
        Settled::of(writes.running == 0, !writes.failed)
    }

    pub(super) fn load(&self, profile: &ProfileId) -> Result<Selection> {
        let Some(dir) = &self.dir else {
            return Ok(Selection::default());
        };
        let bytes = {
            let _serial = self.io.lock();
            dir.read(&filename(profile), LIMIT)?
        };
        let Some(bytes) = bytes else {
            return Ok(Selection::default());
        };
        let mut parts = bytes.splitn(2, |b| *b == b'\n');
        let header = parts.next().unwrap_or_default();
        ensure!(header.len() < 4096, "Invalid wallpaper settings");
        let mut prefs: Preferences = serde_json::from_slice(header)?;
        let photo = parts
            .next()
            .map(|jpeg| Picture::jpeg(jpeg.to_vec()))
            .transpose()?;
        prefs.normalize(photo.is_some());
        Ok(Selection { prefs, photo })
    }

    pub(super) fn save(&self, profile: &ProfileId, ticket: &Arc<()>) -> Result<()> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        let _serial = self.io.lock();
        let Some(selection) = self
            .entries
            .lock()
            .get(profile)
            .filter(|entry| Arc::ptr_eq(&entry.revision, ticket))
            .map(|entry| entry.selection.clone())
        else {
            return Ok(());
        };
        let mut bytes = serde_json::to_vec(&selection.prefs)?;
        if let Some(photo) = &selection.photo {
            bytes.push(b'\n');
            bytes.extend_from_slice(&photo.image.bytes);
        }
        ensure!(bytes.len() <= LIMIT, "Wallpaper too large");
        dir.write_atomic(&filename(profile), &bytes)?;
        Ok(())
    }

    pub fn forget(self: &Arc<Self>, profile: &ProfileId) -> impl FnOnce() + Send + 'static + use<> {
        self.entries.lock().remove(profile);
        let name = filename(profile);
        let store = self.clone();
        let write = self.begin_write();
        move || {
            let _serial = store.io.lock();
            let removed = store
                .dir
                .as_ref()
                .is_none_or(|dir| dir.remove(&name).is_ok());
            if !removed {
                log::warn!("Could not remove a profile wallpaper");
            }
            write.done(removed);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::Wallpapers;
    use crate::host::UiHost;
    use crate::tests::support::Browser;
    use crate::wallpaper::{Mode, change};

    #[gpui::test]
    fn a_queued_wallpaper_edit_holds_the_quit_drain_until_it_is_written(
        cx: &mut gpui::TestAppContext,
    ) {
        let temp = tempfile::tempdir().unwrap();
        let browser = Browser::open_with(cx, |host| host.persist_wallpapers(temp.path()));
        let profile = browser.profile();
        let host: Arc<dyn UiHost> = browser.host.clone();
        cx.run_until_parked();
        let store = host.wallpapers().clone();
        let now = std::time::Instant::now;
        assert_eq!(store.saved_by(now()), ardia_state::settled::Settled::DONE);
        cx.update(|cx| change(&host, &profile, |p| p.mode = Mode::Solid, cx));
        assert!(
            !store.saved_by(now()).finished,
            "a quit right after the edit waits for its write"
        );
        cx.run_until_parked();
        assert_eq!(store.saved_by(now()), ardia_state::settled::Settled::DONE);
        let restored = Wallpapers::new(Some(temp.path())).load(&profile).unwrap();
        assert_eq!(restored.prefs.mode, Mode::Solid);
        drop(browser);
    }

    #[test]
    fn the_quit_drain_reports_writes_in_flight_and_writes_that_never_ran() {
        let store = Arc::new(Wallpapers::default());
        let now = std::time::Instant::now;
        let write = store.begin_write();
        assert_eq!(
            store.saved_by(now()),
            ardia_state::settled::Settled::RUNNING
        );
        let (waiting, waited) = std::sync::mpsc::channel();
        let drain = {
            let store = store.clone();
            std::thread::spawn(move || {
                waiting.send(()).unwrap();
                store.saved_by(now() + std::time::Duration::from_secs(30))
            })
        };
        waited.recv().unwrap();
        write.done(true);
        assert_eq!(drain.join().unwrap(), ardia_state::settled::Settled::DONE);
        drop(store.begin_write());
        assert_eq!(store.saved_by(now()), ardia_state::settled::Settled::FAILED);
    }
}
