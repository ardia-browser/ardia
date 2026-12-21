use crate::cancel::CancelToken;
use crate::folder::{FolderError, SyncFolder};
use crate::keys::SyncKeys;
use ardia_sync_core::vault::{Name, classify, file_name};
use ardia_sync_merge::{Listing, Millis};
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const PARALLEL_READ_WORKERS: usize = 6;

struct ReadJob {
    id: String,
    path: String,
    age: i64,
}

enum ReadOutcome {
    Plain(String, String),
    Damaged(String, i64),
    Missing,
    TimedOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_file_bytes: u64,
    pub max_read_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_file_bytes: 64 * 1024 * 1024,
            max_read_bytes: 96 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VaultError {
    #[error("this device's data is gone from the sync folder")]
    ChainMissing,
    #[error("sync was cancelled")]
    Cancelled,
    #[error("the sync data couldn't be sealed")]
    Seal,
    #[error(transparent)]
    Folder(#[from] FolderError),
}

#[derive(Debug, Default)]
pub struct VaultListing {
    pub listing: Listing,
    pub timed_out: bool,
}

pub struct Vault<'a> {
    pub folder: &'a dyn SyncFolder,
    pub keys: &'a SyncKeys,
    pub cancel: &'a CancelToken,
    pub limits: Limits,
    pub now: Millis,
}

impl Vault<'_> {
    pub fn chain_path(&self) -> String {
        self.keys.chain_tag().to_owned()
    }

    pub fn scope_path(&self, scope: &str) -> String {
        format!("{}/{}", self.keys.chain_tag(), self.keys.scope_tag(scope))
    }

    pub fn chain_exists(&self) -> Result<bool, FolderError> {
        Ok(self
            .folder
            .list("")?
            .iter()
            .any(|e| e.directory && e.name == self.keys.chain_tag()))
    }

    pub fn create_chain(&self) -> Result<(), FolderError> {
        match self.folder.create_directory(&self.chain_path()) {
            Ok(()) | Err(FolderError::Exists) => Ok(()),
            Err(e) => Err(e),
        }
    }

    pub fn read(&self, scope: &str, known: &[String]) -> Result<VaultListing, FolderError> {
        let mut out = VaultListing::default();
        let directory = self.scope_path(scope);
        let scope_tag = self.keys.scope_tag(scope);
        let mut entries = match self.folder.list(&directory) {
            Ok(entries) => entries,
            Err(FolderError::Missing) => return Ok(out),
            Err(e) => return Err(e),
        };
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        let known: HashSet<&str> = known.iter().map(String::as_str).collect();
        let mut present: HashSet<String> = HashSet::new();
        let mut budget = self.limits.max_read_bytes;
        let listing = &mut out.listing;
        let mut jobs = Vec::new();
        for entry in entries.iter().filter(|e| !e.directory) {
            match classify(&entry.name) {
                Name::Pending(id) => {
                    if !present.insert(id.clone()) {
                        continue;
                    }
                    listing.present.push(id.clone());
                    if !known.contains(id.as_str()) {
                        self.folder
                            .start_download(&format!("{directory}/{}", file_name(&id)));
                        listing.pending.push(id);
                    }
                }
                Name::File(id) => {
                    if present.insert(id.clone()) {
                        listing.present.push(id.clone());
                    }
                    if known.contains(id.as_str()) {
                        continue;
                    }
                    let path = format!("{directory}/{}", entry.name);
                    if !entry.downloaded {
                        self.folder.start_download(&path);
                        listing.pending.push(id);
                        continue;
                    }
                    let age = entry.modified_ms.map_or(0, |m| (self.now - m).max(0));
                    if entry.size > self.limits.max_file_bytes {
                        listing.damaged.push((id, age));
                        continue;
                    }
                    if entry.size > budget {
                        listing.pending.push(id);
                        continue;
                    }
                    budget = budget.saturating_sub(entry.size);
                    jobs.push(ReadJob { id, path, age });
                }
                Name::Other => {}
            }
        }
        self.run_read_jobs(&scope_tag, &jobs, &mut out);
        Ok(out)
    }

    fn read_one(&self, scope_tag: &str, job: &ReadJob) -> ReadOutcome {
        if self.cancel.is_cancelled() {
            return ReadOutcome::TimedOut;
        }
        match self.folder.read(&job.path, self.limits.max_file_bytes) {
            Ok(sealed) => match self.keys.open(&sealed, scope_tag, &job.id) {
                Ok(plain) => {
                    ReadOutcome::Plain(job.id.clone(), String::from_utf8_lossy(&plain).into_owned())
                }
                Err(_) => ReadOutcome::Damaged(job.id.clone(), job.age),
            },
            Err(FolderError::TimedOut) => ReadOutcome::TimedOut,
            Err(FolderError::Missing) => ReadOutcome::Missing,
            Err(_) => ReadOutcome::Damaged(job.id.clone(), job.age),
        }
    }

    fn run_read_jobs(&self, scope_tag: &str, jobs: &[ReadJob], out: &mut VaultListing) {
        if jobs.len() <= 1 {
            for job in jobs {
                match self.read_one(scope_tag, job) {
                    ReadOutcome::Plain(id, plain) => out.listing.files.push((id, plain)),
                    ReadOutcome::Damaged(id, age) => out.listing.damaged.push((id, age)),
                    ReadOutcome::Missing => {}
                    ReadOutcome::TimedOut => {
                        out.timed_out = true;
                        return;
                    }
                }
            }
            return;
        }
        let next = AtomicUsize::new(0);
        let timed_out = AtomicBool::new(false);
        let slots: Vec<Mutex<Option<ReadOutcome>>> =
            (0..jobs.len()).map(|_| Mutex::new(None)).collect();
        let workers = jobs.len().min(PARALLEL_READ_WORKERS);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        if self.cancel.is_cancelled() || timed_out.load(Ordering::Acquire) {
                            timed_out.store(true, Ordering::Release);
                            break;
                        }
                        let idx = next.fetch_add(1, Ordering::Relaxed);
                        let Some(job) = jobs.get(idx) else {
                            break;
                        };
                        let outcome = self.read_one(scope_tag, job);
                        let is_timeout = matches!(outcome, ReadOutcome::TimedOut);
                        if let Some(cell) = slots.get(idx)
                            && let Ok(mut slot) = cell.lock()
                        {
                            *slot = Some(outcome);
                        }
                        if is_timeout {
                            timed_out.store(true, Ordering::Release);
                            break;
                        }
                    }
                });
            }
        });
        for slot in slots {
            match slot.into_inner().ok().flatten() {
                Some(ReadOutcome::Plain(id, plain)) => out.listing.files.push((id, plain)),
                Some(ReadOutcome::Damaged(id, age)) => out.listing.damaged.push((id, age)),
                Some(ReadOutcome::Missing) => {}
                Some(ReadOutcome::TimedOut) | None => {
                    out.timed_out = true;
                    return;
                }
            }
        }
        if timed_out.load(Ordering::Acquire) {
            out.timed_out = true;
        }
    }

    pub fn write(&self, scope: &str, payload: &[u8], id: &str) -> Result<(), VaultError> {
        self.write_unless(scope, payload, id, &|| false).map(|_| ())
    }

    pub fn write_unless(
        &self,
        scope: &str,
        payload: &[u8],
        id: &str,
        expired: &dyn Fn() -> bool,
    ) -> Result<bool, VaultError> {
        if self.cancel.is_cancelled() {
            return Err(VaultError::Cancelled);
        }
        let sealed = self
            .keys
            .seal(payload, &self.keys.scope_tag(scope), id)
            .map_err(|_| VaultError::Seal)?;
        if !self.chain_exists()? {
            return Err(VaultError::ChainMissing);
        }
        let directory = self.scope_path(scope);
        match self.folder.create_directory(&directory) {
            Ok(()) | Err(FolderError::Exists) => {}
            Err(e) => return Err(self.missing_or(e)),
        }
        if expired() {
            return Ok(false);
        }
        self.folder
            .write(&format!("{directory}/{}", file_name(id)), &sealed)
            .map(|()| true)
            .map_err(|e| self.missing_or(e))
    }

    fn missing_or(&self, error: FolderError) -> VaultError {
        if error != FolderError::TimedOut && !self.chain_exists().unwrap_or(true) {
            VaultError::ChainMissing
        } else {
            VaultError::Folder(error)
        }
    }

    pub fn remove(&self, scope: &str, ids: &[String]) -> Result<(), FolderError> {
        let directory = self.scope_path(scope);
        let mut first = None;
        for id in ids {
            match self
                .folder
                .remove(&format!("{directory}/{}", file_name(id)))
            {
                Ok(()) | Err(FolderError::Missing) => {}
                Err(e) => first = first.or(Some(e)),
            }
            self.folder
                .remove(&format!("{directory}/.{id}.nns.icloud"))
                .ok();
        }
        first.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::{FolderEntry, MemoryFolder};
    use std::sync::Barrier;

    struct ParallelCheckFolder {
        inner: MemoryFolder,
        barrier: Barrier,
        active: AtomicUsize,
        peak: AtomicUsize,
    }

    impl SyncFolder for ParallelCheckFolder {
        fn list(&self, path: &str) -> Result<Vec<FolderEntry>, FolderError> {
            self.inner.list(path)
        }

        fn read(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FolderError> {
            let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(now, Ordering::SeqCst);
            self.barrier.wait();
            let bytes = self.inner.read(path, max_bytes);
            self.active.fetch_sub(1, Ordering::SeqCst);
            bytes
        }

        fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FolderError> {
            self.inner.write(path, bytes)
        }

        fn create_directory(&self, path: &str) -> Result<(), FolderError> {
            self.inner.create_directory(path)
        }

        fn remove(&self, path: &str) -> Result<(), FolderError> {
            self.inner.remove(path)
        }
    }

    #[test]
    fn vault_reads_multiple_files_in_parallel_and_preserves_sorted_order()
    -> Result<(), Box<dyn std::error::Error>> {
        let keys = SyncKeys::from_entropy(&[7u8; 32])?;
        let folder = ParallelCheckFolder {
            inner: MemoryFolder::new(),
            barrier: Barrier::new(2),
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        };
        let cancel = CancelToken::new();
        let vault = Vault {
            folder: &folder,
            keys: &keys,
            cancel: &cancel,
            limits: Limits::default(),
            now: 1_000,
        };
        vault.create_chain()?;
        vault.write("global", br#"{"n":2}"#, "bbbbbbbbbbbbbbbbbbbbbbbbbb")?;
        vault.write("global", br#"{"n":1}"#, "aaaaaaaaaaaaaaaaaaaaaaaaaa")?;

        let result = vault.read("global", &[])?;
        assert!(!result.timed_out);
        assert!(folder.peak.load(Ordering::SeqCst) >= 2);
        assert_eq!(
            result.listing.files,
            vec![
                (
                    "aaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
                    r#"{"n":1}"#.to_owned()
                ),
                (
                    "bbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
                    r#"{"n":2}"#.to_owned()
                ),
            ]
        );
        Ok(())
    }
}
