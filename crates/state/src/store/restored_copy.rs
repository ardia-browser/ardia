use super::*;
use crate::persistence::session::{SESSION, SessionSource};

const RESTORED_COPY_SAVE_WAIT: Duration = Duration::from_secs(5);

impl BrowserStore {
    pub(super) fn save_at_launch(&self, dir: &DataDir, report: &LoadReport, seed_profiles: bool) {
        let replaces_a_missing_session =
            matches!(report.source, SessionSource::Backup { .. }) && !dir.exists(SESSION);
        if replaces_a_missing_session || seed_profiles {
            let dirty = Dirty {
                session: true,
                ..Dirty::default()
            };
            self.mark_dirty(dirty, Duration::ZERO);
        }
        if replaces_a_missing_session {
            self.flush(RESTORED_COPY_SAVE_WAIT);
        }
    }
}
