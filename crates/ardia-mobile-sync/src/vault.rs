use crate::cancel::CancelToken;
use crate::folder::{FolderError, SyncFolder};
use crate::keys::SyncKeys;
use ardia_sync_core::vault::{Name, classify, file_name};
use ardia_sync_merge::{Listing, Millis};
use std::collections::HashSet;
use std::sync::{Condvar, Mutex};

const PARALLEL_READ_WORKERS: usize = 6;

struct ReadJob {
    id: String,
    path: String,
    size: u64,
    age: i64,
}

enum ReadOutcome {
    Plain(String, String, u64),
    Damaged(String, i64, u64),
    Missing,
    Pending(String),
    RetrySerial { bytes_read: u64, stale: bool },
    TimedOut,
}

struct ReadQueue {
    remaining: u64,
    reserved: u64,
    in_flight: usize,
    next_index: usize,
    retry_queue: std::collections::VecDeque<usize>,
    exclusive_in_flight: bool,
    stale_metadata: bool,
    timed_out: bool,
    outcomes: Vec<Option<ReadOutcome>>,
}

struct ClaimedJob {
    idx: usize,
    reserved: u64,
    max_bytes: u64,
    exclusive: bool,
}

enum Claim {
    Run(ClaimedJob),
    Done,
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
                    jobs.push(ReadJob {
                        id,
                        path,
                        size: entry.size,
                        age,
                    });
                }
                Name::Other => {}
            }
        }
        self.run_read_jobs(&scope_tag, &jobs, &mut out);
        out.listing.damaged.sort_by(|a, b| a.0.cmp(&b.0));
        out.listing.pending.sort();
        Ok(out)
    }

    fn read_one(&self, scope_tag: &str, job: &ReadJob, max_bytes: u64) -> ReadOutcome {
        if self.cancel.is_cancelled() {
            return ReadOutcome::TimedOut;
        }
        match self.folder.read(&job.path, max_bytes) {
            Ok(sealed) => {
                let bytes = u64::try_from(sealed.len()).unwrap_or(u64::MAX);
                match self.keys.open(&sealed, scope_tag, &job.id) {
                    Ok(plain) => ReadOutcome::Plain(
                        job.id.clone(),
                        String::from_utf8_lossy(&plain).into_owned(),
                        bytes,
                    ),
                    Err(_) if max_bytes < self.limits.max_file_bytes => ReadOutcome::RetrySerial {
                        bytes_read: bytes,
                        stale: false,
                    },
                    Err(_) => ReadOutcome::Damaged(job.id.clone(), job.age, bytes),
                }
            }
            Err(FolderError::TooLarge) if max_bytes < self.limits.max_file_bytes => {
                ReadOutcome::RetrySerial {
                    bytes_read: 0,
                    stale: true,
                }
            }
            Err(FolderError::TooLargeRead(bytes_read))
                if max_bytes < self.limits.max_file_bytes =>
            {
                ReadOutcome::RetrySerial {
                    bytes_read,
                    stale: true,
                }
            }
            Err(FolderError::TimedOut) => ReadOutcome::TimedOut,
            Err(FolderError::Missing) => ReadOutcome::Missing,
            Err(_) if max_bytes < self.limits.max_file_bytes => ReadOutcome::RetrySerial {
                bytes_read: 0,
                stale: false,
            },
            Err(_) => ReadOutcome::Damaged(job.id.clone(), job.age, 0),
        }
    }

    fn claim_next(&self, queue: &Mutex<ReadQueue>, cvar: &Condvar, jobs: &[ReadJob]) -> Claim {
        let Ok(mut state) = queue.lock() else {
            return Claim::Done;
        };
        loop {
            if state.exclusive_in_flight {
                state = match cvar.wait(state) {
                    Ok(guard) => guard,
                    Err(_) => return Claim::Done,
                };
                continue;
            }
            if let Some(&retry_idx) = state.retry_queue.front() {
                if self.cancel.is_cancelled() || state.timed_out {
                    state.timed_out = true;
                    cvar.notify_all();
                    return Claim::Done;
                }
                if state.in_flight > 0 {
                    state = match cvar.wait(state) {
                        Ok(guard) => guard,
                        Err(_) => return Claim::Done,
                    };
                    continue;
                }
                state.retry_queue.pop_front();
                if let Some(job) = jobs.get(retry_idx) {
                    if state.remaining == 0 && self.limits.max_read_bytes > 0 {
                        if let Some(slot) = state.outcomes.get_mut(retry_idx) {
                            *slot = Some(ReadOutcome::Pending(job.id.clone()));
                        }
                        continue;
                    }
                    state.exclusive_in_flight = true;
                    state.in_flight += 1;
                    return Claim::Run(ClaimedJob {
                        idx: retry_idx,
                        reserved: 0,
                        max_bytes: self.limits.max_file_bytes,
                        exclusive: true,
                    });
                }
                continue;
            }
            let Some(job) = jobs.get(state.next_index) else {
                return Claim::Done;
            };
            if self.cancel.is_cancelled() || state.timed_out {
                state.timed_out = true;
                cvar.notify_all();
                return Claim::Done;
            }
            let available = state.remaining.saturating_sub(state.reserved);
            let fills_available = job.size > 0 && job.size.saturating_add(1) >= available;
            if (state.stale_metadata || job.size == 0 || fills_available) && state.in_flight > 0 {
                state = match cvar.wait(state) {
                    Ok(guard) => guard,
                    Err(_) => return Claim::Done,
                };
                continue;
            }
            let fits = job.size <= available;
            if fits {
                let idx = state.next_index;
                state.next_index += 1;
                let exclusive = state.stale_metadata || job.size == 0 || fills_available;
                let cap = if exclusive {
                    self.limits.max_file_bytes
                } else {
                    job.size.min(self.limits.max_file_bytes)
                };
                let reserved = if exclusive {
                    job.size
                } else {
                    job.size.saturating_add(1)
                };
                state.reserved = state.reserved.saturating_add(reserved);
                state.in_flight += 1;
                if exclusive {
                    state.exclusive_in_flight = true;
                }
                return Claim::Run(ClaimedJob {
                    idx,
                    reserved,
                    max_bytes: cap,
                    exclusive,
                });
            }
            if state.in_flight > 0 {
                state = match cvar.wait(state) {
                    Ok(guard) => guard,
                    Err(_) => return Claim::Done,
                };
                continue;
            }
            let idx = state.next_index;
            state.next_index += 1;
            if let Some(slot) = state.outcomes.get_mut(idx) {
                *slot = Some(ReadOutcome::Pending(job.id.clone()));
            }
        }
    }

    fn finish_job(
        queue: &Mutex<ReadQueue>,
        cvar: &Condvar,
        claimed: &ClaimedJob,
        listed_size: u64,
        outcome: ReadOutcome,
    ) {
        if let Ok(mut state) = queue.lock() {
            state.in_flight = state.in_flight.saturating_sub(1);
            state.reserved = state.reserved.saturating_sub(claimed.reserved);
            if claimed.exclusive {
                state.exclusive_in_flight = false;
            }
            match &outcome {
                ReadOutcome::RetrySerial { bytes_read, stale } => {
                    if *stale {
                        state.stale_metadata = true;
                    }
                    state.remaining = state.remaining.saturating_sub(*bytes_read);
                    state.retry_queue.push_back(claimed.idx);
                    cvar.notify_all();
                    return;
                }
                ReadOutcome::Plain(_, _, bytes) | ReadOutcome::Damaged(_, _, bytes) => {
                    if *bytes > listed_size {
                        state.stale_metadata = true;
                    }
                    state.remaining = state.remaining.saturating_sub(*bytes);
                }
                ReadOutcome::TimedOut => state.timed_out = true,
                ReadOutcome::Missing | ReadOutcome::Pending(_) => {}
            }
            if let Some(slot) = state.outcomes.get_mut(claimed.idx) {
                *slot = Some(outcome);
            }
            cvar.notify_all();
        }
    }

    fn run_read_jobs(&self, scope_tag: &str, jobs: &[ReadJob], out: &mut VaultListing) {
        if jobs.is_empty() {
            return;
        }
        let queue = Mutex::new(ReadQueue {
            remaining: self.limits.max_read_bytes,
            reserved: 0,
            in_flight: 0,
            next_index: 0,
            retry_queue: std::collections::VecDeque::new(),
            exclusive_in_flight: false,
            stale_metadata: false,
            timed_out: false,
            outcomes: (0..jobs.len()).map(|_| None).collect(),
        });
        let cvar = Condvar::new();
        let workers = jobs.len().min(PARALLEL_READ_WORKERS);
        if workers == 1 {
            while let Claim::Run(claimed) = self.claim_next(&queue, &cvar, jobs) {
                if let Some(job) = jobs.get(claimed.idx) {
                    let outcome = self.read_one(scope_tag, job, claimed.max_bytes);
                    Self::finish_job(&queue, &cvar, &claimed, job.size, outcome);
                }
            }
        } else {
            std::thread::scope(|scope| {
                for _ in 0..workers {
                    scope.spawn(|| {
                        while let Claim::Run(claimed) = self.claim_next(&queue, &cvar, jobs) {
                            if let Some(job) = jobs.get(claimed.idx) {
                                let outcome = self.read_one(scope_tag, job, claimed.max_bytes);
                                Self::finish_job(&queue, &cvar, &claimed, job.size, outcome);
                            }
                        }
                    });
                }
            });
        }
        let Ok(state) = queue.into_inner() else {
            out.timed_out = true;
            return;
        };
        for outcome in state.outcomes {
            match outcome {
                Some(ReadOutcome::Plain(id, plain, _)) => out.listing.files.push((id, plain)),
                Some(ReadOutcome::Damaged(id, age, _)) => out.listing.damaged.push((id, age)),
                Some(ReadOutcome::Pending(id)) => out.listing.pending.push(id),
                Some(ReadOutcome::Missing) => {}
                Some(ReadOutcome::RetrySerial { .. } | ReadOutcome::TimedOut) | None => {
                    out.timed_out = true;
                }
            }
        }
        if state.timed_out {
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
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    struct FailingPrefixFolder {
        inner: MemoryFolder,
        fail_names: HashSet<String>,
        fake_sizes: std::collections::HashMap<String, u64>,
        bytes_read: std::sync::atomic::AtomicU64,
    }

    impl SyncFolder for FailingPrefixFolder {
        fn list(&self, path: &str) -> Result<Vec<FolderEntry>, FolderError> {
            let mut entries = self.inner.list(path)?;
            for entry in &mut entries {
                if let Some(&size) = self.fake_sizes.get(&entry.name) {
                    entry.size = size;
                }
            }
            Ok(entries)
        }

        fn read(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FolderError> {
            let name = path.rsplit('/').next().unwrap_or(path);
            if self.fail_names.contains(name) {
                return Err(FolderError::Io("simulated failure".into()));
            }
            let bytes = self.inner.read(path, max_bytes)?;
            self.bytes_read.fetch_add(
                u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                Ordering::SeqCst,
            );
            Ok(bytes)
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
    fn failed_reads_reclaim_budget_so_later_files_still_read()
    -> Result<(), Box<dyn std::error::Error>> {
        let keys = SyncKeys::from_entropy(&[5u8; 32])?;
        let mut fail_names = HashSet::new();
        fail_names.insert("aaaaaaaaaaaaaaaaaaaaaaaaaa.nns".to_owned());
        fail_names.insert("bbbbbbbbbbbbbbbbbbbbbbbbbb.nns".to_owned());
        let mut fake_sizes = std::collections::HashMap::new();
        fake_sizes.insert("aaaaaaaaaaaaaaaaaaaaaaaaaa.nns".to_owned(), 64 * 1024);
        fake_sizes.insert("bbbbbbbbbbbbbbbbbbbbbbbbbb.nns".to_owned(), 32 * 1024);
        let folder = FailingPrefixFolder {
            inner: MemoryFolder::new(),
            fail_names,
            fake_sizes,
            bytes_read: std::sync::atomic::AtomicU64::new(0),
        };
        let cancel = CancelToken::new();
        let vault = Vault {
            folder: &folder,
            keys: &keys,
            cancel: &cancel,
            limits: Limits {
                max_file_bytes: 64 * 1024,
                max_read_bytes: 96 * 1024,
            },
            now: 1_000,
        };
        vault.create_chain()?;
        vault.write("global", br#"{"n":1}"#, "aaaaaaaaaaaaaaaaaaaaaaaaaa")?;
        vault.write("global", br#"{"n":2}"#, "bbbbbbbbbbbbbbbbbbbbbbbbbb")?;
        vault.write("global", br#"{"n":3}"#, "cccccccccccccccccccccccccc")?;

        let result = vault.read("global", &[])?;
        assert!(!result.timed_out);
        assert_eq!(result.listing.pending, Vec::<String>::new());
        assert_eq!(result.listing.damaged.len(), 2);
        assert_eq!(
            result.listing.files,
            vec![(
                "cccccccccccccccccccccccccc".to_owned(),
                r#"{"n":3}"#.to_owned()
            )]
        );
        Ok(())
    }

    #[test]
    fn stale_listed_sizes_reconcile_against_actual_read_bytes()
    -> Result<(), Box<dyn std::error::Error>> {
        let keys = SyncKeys::from_entropy(&[6u8; 32])?;
        let mut fake_sizes = std::collections::HashMap::new();
        let ids = [
            "aaaaaaaaaaaaaaaaaaaaaaaaaa",
            "bbbbbbbbbbbbbbbbbbbbbbbbbb",
            "cccccccccccccccccccccccccc",
            "dddddddddddddddddddddddddd",
            "eeeeeeeeeeeeeeeeeeeeeeeeee",
            "ffffffffffffffffffffffffff",
            "gggggggggggggggggggggggggg",
            "hhhhhhhhhhhhhhhhhhhhhhhhhh",
        ];
        for id in ids {
            fake_sizes.insert(format!("{id}.nns"), 100);
        }
        let folder = FailingPrefixFolder {
            inner: MemoryFolder::new(),
            fail_names: HashSet::new(),
            fake_sizes,
            bytes_read: std::sync::atomic::AtomicU64::new(0),
        };
        let cancel = CancelToken::new();
        let payload = format!(r#"{{"p":"{}"}}"#, "x".repeat(4096));
        let budget = 2 * 4096;
        let vault = Vault {
            folder: &folder,
            keys: &keys,
            cancel: &cancel,
            limits: Limits {
                max_file_bytes: 64 * 1024,
                max_read_bytes: budget,
            },
            now: 1_000,
        };
        vault.create_chain()?;
        for id in ids {
            vault.write("global", payload.as_bytes(), id)?;
        }

        let result = vault.read("global", &[])?;
        assert!(!result.timed_out);
        assert_eq!(result.listing.files.len(), 2);
        assert_eq!(result.listing.pending.len(), ids.len() - 2);
        assert!(folder.bytes_read.load(Ordering::SeqCst) <= budget + 4096);
        Ok(())
    }

    #[test]
    fn corrupt_files_filling_budget_make_progress_to_damaged()
    -> Result<(), Box<dyn std::error::Error>> {
        let keys = SyncKeys::from_entropy(&[8u8; 32])?;
        let folder = MemoryFolder::new();
        let cancel = CancelToken::new();
        let vault = Vault {
            folder: &folder,
            keys: &keys,
            cancel: &cancel,
            limits: Limits {
                max_file_bytes: 200,
                max_read_bytes: 100,
            },
            now: 1_000,
        };
        vault.create_chain()?;
        let scope_dir = vault.scope_path("global");
        folder.create_directory(&scope_dir)?;
        folder.write(
            &format!("{scope_dir}/aaaaaaaaaaaaaaaaaaaaaaaaaa.nns"),
            &[0xAA; 100],
        )?;

        let single = vault.read("global", &[])?;
        assert!(!single.timed_out);
        assert_eq!(single.listing.pending, Vec::<String>::new());
        assert_eq!(single.listing.damaged.len(), 1);
        assert_eq!(
            single.listing.damaged.first().map(|entry| entry.0.as_str()),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaa")
        );

        let folder2 = MemoryFolder::new();
        let vault2 = Vault {
            folder: &folder2,
            keys: &keys,
            cancel: &cancel,
            limits: Limits {
                max_file_bytes: 200,
                max_read_bytes: 100,
            },
            now: 1_000,
        };
        vault2.create_chain()?;
        folder2.create_directory(&scope_dir)?;
        folder2.write(
            &format!("{scope_dir}/aaaaaaaaaaaaaaaaaaaaaaaaaa.nns"),
            &[0xAA; 60],
        )?;
        folder2.write(
            &format!("{scope_dir}/bbbbbbbbbbbbbbbbbbbbbbbbbb.nns"),
            &[0xBB; 40],
        )?;

        let first = vault2.read("global", &[])?;
        assert!(!first.timed_out);
        assert_eq!(first.listing.damaged.len(), 1);
        assert_eq!(
            first.listing.damaged.first().map(|entry| entry.0.as_str()),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(
            first.listing.pending,
            vec!["bbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned()]
        );

        let second = vault2.read("global", &["aaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned()])?;
        assert!(!second.timed_out);
        assert_eq!(second.listing.pending, Vec::<String>::new());
        assert_eq!(second.listing.damaged.len(), 1);
        assert_eq!(
            second.listing.damaged.first().map(|entry| entry.0.as_str()),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
        Ok(())
    }

    struct TimeoutFirstFolder {
        inner: MemoryFolder,
        timeout_name: String,
        barrier: Barrier,
    }

    impl SyncFolder for TimeoutFirstFolder {
        fn list(&self, path: &str) -> Result<Vec<FolderEntry>, FolderError> {
            self.inner.list(path)
        }

        fn read(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FolderError> {
            self.barrier.wait();
            let name = path.rsplit('/').next().unwrap_or(path);
            if name == self.timeout_name {
                return Err(FolderError::TimedOut);
            }
            self.inner.read(path, max_bytes)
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
    fn timeout_on_earlier_job_preserves_later_completed_outcomes()
    -> Result<(), Box<dyn std::error::Error>> {
        let keys = SyncKeys::from_entropy(&[9u8; 32])?;
        let folder = TimeoutFirstFolder {
            inner: MemoryFolder::new(),
            timeout_name: "aaaaaaaaaaaaaaaaaaaaaaaaaa.nns".to_owned(),
            barrier: Barrier::new(2),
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
        vault.write("global", br#"{"n":1}"#, "aaaaaaaaaaaaaaaaaaaaaaaaaa")?;
        vault.write("global", br#"{"n":2}"#, "bbbbbbbbbbbbbbbbbbbbbbbbbb")?;

        let result = vault.read("global", &[])?;
        assert!(result.timed_out);
        assert_eq!(
            result.listing.files,
            vec![(
                "bbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
                r#"{"n":2}"#.to_owned()
            )]
        );
        Ok(())
    }
}
