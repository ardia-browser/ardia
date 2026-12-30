use super::SessionFiles;
use crate::model::Millis;
use crate::persistence::PersistError;

impl SessionFiles {
    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn dir(&self) -> &super::DataDir {
        &self.dir
    }

    pub fn holds(&self, json: &str) -> bool {
        !self.keep_aside
            && !self.target_unusable
            && !self.recovery_present
            && self.premigration.is_none()
            && !self.dir.fence().is_closed()
            && self.written.holds(json.as_bytes())
    }

    pub fn write_session(&mut self, json: &str, now: Millis) -> Result<bool, PersistError> {
        if self.holds(json) {
            return Ok(false);
        }
        self.written.forget();
        self.write_session_with(
            json,
            now,
            |dir, target, at| dir.keep_aside(target, at),
            |dir, target, bytes| dir.write_atomic(target, bytes),
        )
        .map(|()| true)
    }
}

pub(super) fn infer_containers(data: &mut super::SessionData, missing: bool) {
    if !missing {
        return;
    }
    data.settings.containers_enabled = data.profiles.values().any(|p| {
        !p.containers.is_empty() && p.containers != crate::profiles::default_containers(&p.id)
    }) || data.tabs.values().any(|t| t.container_id.is_some())
        || data.closed.snapshots().any(|t| t.container_id.is_some())
        || data
            .parked_pins
            .values()
            .any(|park| park.tabs.iter().any(|t| t.snapshot.container_id.is_some()));
}
