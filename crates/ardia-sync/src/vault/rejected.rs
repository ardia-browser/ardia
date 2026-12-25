use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use parking_lot::Mutex;

use crate::folder_news::Look;

const READ_AGAIN_AFTER: Duration = Duration::from_secs(5 * 60);

struct Rejection {
    look: Look,
    read_at: Instant,
}

#[derive(Default)]
pub(crate) struct InFolder(HashMap<String, Rejection>);

#[derive(Default)]
pub(crate) struct Rejected {
    folders: Mutex<HashMap<PathBuf, InFolder>>,
    #[cfg(test)]
    ahead: Mutex<Duration>,
}

impl Rejected {
    #[cfg(not(test))]
    pub(super) fn now(&self) -> Instant {
        Instant::now()
    }

    #[cfg(test)]
    pub(super) fn now(&self) -> Instant {
        Instant::now() + *self.ahead.lock()
    }

    pub(super) fn take(&self, folder: &Path) -> InFolder {
        self.folders.lock().remove(folder).unwrap_or_default()
    }

    pub(super) fn keep(&self, folder: PathBuf, rejected: InFolder) {
        if !rejected.0.is_empty() {
            self.folders.lock().insert(folder, rejected);
        }
    }

    #[cfg(test)]
    pub(super) fn pass(&self, time: Duration) {
        *self.ahead.lock() += time;
    }
}

impl InFolder {
    pub(super) fn unchanged(
        &mut self,
        id: &str,
        path: &Path,
        now: Instant,
    ) -> Option<(Look, Instant)> {
        let known = self.0.remove(id)?;
        let fresh = now.saturating_duration_since(known.read_at) < READ_AGAIN_AFTER;
        (fresh && Look::at(path).as_ref() == Some(&known.look))
            .then_some((known.look, known.read_at))
    }

    pub(super) fn add(&mut self, id: String, look: Look, read_at: Instant) {
        self.0.insert(id, Rejection { look, read_at });
    }
}

pub(super) fn age_ms(modified: SystemTime) -> i64 {
    SystemTime::now()
        .duration_since(modified)
        .map_or(0, |age| age.as_millis() as i64)
        .max(0)
}

#[cfg(test)]
#[path = "rejected_tests.rs"]
mod tests;
