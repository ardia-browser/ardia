use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use super::PARTIAL_SUFFIX;

pub(super) struct Staged {
    partial: PathBuf,
    path: PathBuf,
}

impl Staged {
    pub(super) fn write(folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<Self> {
        let staged = Self {
            partial: folder.join(format!(
                "{name}.{}{PARTIAL_SUFFIX}",
                uuid::Uuid::new_v4().simple()
            )),
            path: folder.join(name),
        };
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged.partial)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(staged)
    }

    pub(super) fn publish(self) -> std::io::Result<()> {
        std::fs::rename(&self.partial, &self.path)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        std::fs::remove_file(&self.partial).ok();
    }
}
