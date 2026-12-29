use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub use crate::platform::web_extensions::{set_enabled, settle};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebExtension {
    pub id: String,
    pub version: String,
    pub folder: PathBuf,
    pub apis: BTreeSet<String>,
    pub hosts: BTreeSet<String>,
}

impl WebExtension {
    pub(crate) fn same_files(&self, other: &WebExtension) -> bool {
        self.version == other.version && self.folder == other.folder
    }

    fn keeps_running_as(&self, next: &WebExtension) -> bool {
        self.same_files(next) && next.hosts.is_superset(&self.hosts)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub unload: Vec<String>,
    pub load: Vec<WebExtension>,
    pub regrant: Vec<WebExtension>,
}

pub fn change(loaded: &BTreeMap<String, WebExtension>, wanted: &[WebExtension]) -> Change {
    let mut change = Change::default();
    for (id, current) in loaded {
        if !wanted
            .iter()
            .any(|next| next.id == *id && current.keeps_running_as(next))
        {
            change.unload.push(id.clone());
        }
    }
    for next in wanted {
        match loaded.get(&next.id) {
            Some(current) if current == next => {}
            Some(current) if current.keeps_running_as(next) => change.regrant.push(next.clone()),
            _ => change.load.push(next.clone()),
        }
    }
    change
}

#[cfg(test)]
mod tests;
