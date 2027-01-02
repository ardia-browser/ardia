use super::list::{Boosts, VERSION, document_name, key_of_document};
use crate::persistence::documents::{DocRead, read_versioned, write_versioned};
use crate::persistence::{DataDir, PersistError};

pub fn load(dir: &DataDir) -> Boosts {
    let mut boosts = Boosts::default();
    for name in dir.list(super::list::PREFIX) {
        let Some(key) = key_of_document(&name) else {
            continue;
        };
        let list = match read_versioned(dir, &name, "version", VERSION) {
            DocRead::Usable { doc, .. } => Boosts::from_doc(&doc),
            _ => Vec::new(),
        };
        boosts.load(key, list);
    }
    boosts
}

pub fn save(dir: &DataDir, boosts: &Boosts) -> Result<(), PersistError> {
    let mut first = None;
    for key in boosts.gone() {
        if let Err(problem) = dir.remove(&document_name(key)) {
            first.get_or_insert(problem);
        }
    }
    for (key, list) in boosts.lists() {
        if let Err(problem) = write_versioned(
            dir,
            &document_name(key),
            "version",
            VERSION,
            Boosts::doc_of(list),
        ) {
            first.get_or_insert(problem);
        }
    }
    first.map_or(Ok(()), Err)
}
