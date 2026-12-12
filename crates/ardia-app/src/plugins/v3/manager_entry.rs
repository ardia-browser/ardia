use super::super::discovery::Found;
use super::super::grants;
use super::{Manager, Running};

pub(super) struct Entry {
    pub(super) found: Found,
    pub(super) running: Option<Running>,
    pub(super) failure: Option<String>,
    pub(super) unsaved: Vec<String>,
    pub(super) announced: bool,
}

impl Entry {
    pub(super) fn problems(&self) -> Vec<String> {
        self.problems_while(false)
    }

    pub(super) fn problems_while(&self, safe_mode: bool) -> Vec<String> {
        let mut problems = self
            .found
            .manifest
            .as_ref()
            .err()
            .cloned()
            .unwrap_or_default();
        problems.extend(self.failure.iter().filter(|_| !safe_mode).cloned());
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

impl Manager {
    pub(super) fn write_book<T>(&self, change: impl FnOnce(&mut grants::GrantBook) -> T) -> T {
        let mut book = self.book.lock();
        let landed = book.landed();
        let changed = change(&mut book);
        if book.landed() != landed {
            for entry in self.plugins.lock().values_mut() {
                entry.unsaved.clear();
            }
        }
        changed
    }

    pub(super) fn wants_to_run(&self, id: &str) -> bool {
        !self.refuses_in_safe_mode() && self.effective(id).is_some_and(|grant| grant.enabled)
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
            grants.is_some_and(|grants| grants::effective(manifest, grants).enabled)
        })
}
