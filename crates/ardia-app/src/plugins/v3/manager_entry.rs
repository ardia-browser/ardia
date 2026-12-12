use super::super::discovery::Found;
use super::super::grants;
use super::Running;

pub(super) struct Entry {
    pub(super) found: Found,
    pub(super) running: Option<Running>,
    pub(super) failure: Option<String>,
    pub(super) unsaved: Vec<String>,
    pub(super) announced: bool,
}

impl Entry {
    pub(super) fn problems(&self) -> Vec<String> {
        let mut problems = self
            .found
            .manifest
            .as_ref()
            .err()
            .cloned()
            .unwrap_or_default();
        problems.extend(self.failure.iter().cloned());
        problems.extend(self.unsaved.iter().cloned());
        problems
    }

    pub(super) fn rediscovered(&mut self, found: Found) {
        let changed = self.found.dir != found.dir
            || self.found.source != found.source
            || self.found.manifest != found.manifest;
        if changed {
            self.failure = None;
        }
        self.found = found;
    }
}

pub(super) fn still_approved(
    found: &Found,
    running: &Running,
    grants: Option<&grants::Grants>,
) -> bool {
    found.source == running.source
        && found.dir == running.dir
        && found.manifest.as_ref().is_ok_and(|manifest| {
            manifest.capability_hash() == running.ctx.manifest.capability_hash()
                && grants.is_some_and(|grants| grants::effective(manifest, grants).enabled)
        })
}
