use std::path::Path;

use super::{SyncEngine, TurnOnError, vault};

const HOLDS_DATA: &str = "it already holds synced data. Enter your recovery phrase to join it.";

impl SyncEngine {
    pub fn turn_on(&self, folder: &str) -> Result<(), TurnOnError> {
        self.set_up_in(folder, true)
    }

    pub fn turn_on_in_empty(&self, folder: &str) -> Result<(), TurnOnError> {
        self.set_up_in(folder, false)
    }
}

pub(super) fn check_folder(folder: &str, beside_data: bool) -> Result<(), TurnOnError> {
    match vault::has_sync_data(Path::new(folder)) {
        Ok(true) if !beside_data => Err(TurnOnError::Folder(HOLDS_DATA.to_owned())),
        Ok(_) => Ok(()),
        Err(problem) => Err(TurnOnError::Folder(problem.to_string())),
    }
}
