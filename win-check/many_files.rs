use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;

const SCOPE: &str = "app";

#[derive(Default)]
struct Asked {
    waiting: bool,
    status: AtomicUsize,
    start: AtomicUsize,
}

impl Ubiquity for Asked {
    fn downloading(&self, _: &Path) -> bool {
        self.status.fetch_add(1, Ordering::Relaxed);
        self.waiting
    }
    fn start_download(&self, _: &Path) {
        self.start.fetch_add(1, Ordering::Relaxed);
    }
}

struct Shared {
    dir: tempfile::TempDir,
    keys: Arc<SyncKeys>,
    ids: Vec<String>,
}

impl Shared {
    fn with(files: usize, payload: usize) -> Shared {
        let dir = tempfile::tempdir().unwrap();
        let keys = Arc::new(SyncKeys::new(&[7u8; 32]));
        let mut folder = Shared {
            dir,
            keys,
            ids: Vec::new(),
        };
        let vault = folder.vault(Arc::new(PlainFolders));
        vault.create_chain().unwrap();
        let text = "x".repeat(payload);
        for _ in 0..files {
            folder.ids.push(vault.write(SCOPE, &text).unwrap());
        }
        folder
    }

    fn vault(&self, ubiquity: Arc<dyn Ubiquity>) -> Vault {
        Vault::new(self.dir.path(), self.keys.clone(), ubiquity)
    }

    fn path(&self, id: &str) -> PathBuf {
        let vault = self.vault(Arc::new(PlainFolders));
        vault
            .chain_path()
            .join(self.keys.scope_tag(SCOPE))
            .join(format!("{id}.{}", vault::FILE_EXTENSION))
    }

    fn damage(&self) {
        for id in &self.ids {
            let path = self.path(id);
            let mut bytes = std::fs::read(&path).unwrap();
            let last = bytes.len() - 1;
            bytes[last] ^= 1;
            std::fs::write(&path, bytes).unwrap();
        }
    }
}

fn typical(mut round: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..5)
        .map(|_| {
            let began = Instant::now();
            round();
            began.elapsed()
        })
        .collect();
    times.sort();
    times[2]
}

#[test]
fn measure_known_waiting_and_bad_files() {
    let none = HashSet::new();
    for files in [500, 2_000, 5_000] {
        for payload in [2_000, 60_000] {
            let folder = Shared::with(files, payload);
            let known: HashSet<String> = folder.ids.iter().cloned().collect();
            let plain = folder.vault(Arc::new(PlainFolders));
            let settled = typical(|| {
                let listing = plain.read_scope(SCOPE, &known).unwrap();
                assert!(listing.files.is_empty());
            });
            let asked = Arc::new(Asked {
                waiting: true,
                ..Asked::default()
            });
            let cloud = folder.vault(asked.clone());
            let waiting = typical(|| {
                let listing = cloud.read_scope(SCOPE, &none).unwrap();
                assert_eq!(listing.pending.len(), files);
            });
            let calls = (
                asked.status.load(Ordering::Relaxed),
                asked.start.load(Ordering::Relaxed),
            );
            let fresh = typical(|| {
                let listing = plain.read_scope(SCOPE, &none).unwrap();
                assert_eq!(listing.files.len(), files);
            });
            let held: usize = {
                let listing = plain.read_scope(SCOPE, &none).unwrap();
                listing.files.iter().map(|(_, text)| text.len()).sum()
            };
            folder.damage();
            let bad = typical(|| {
                let listing = plain.read_scope(SCOPE, &none).unwrap();
                assert_eq!(listing.damaged.len(), files);
            });
            println!(
                "MEASURED files {files} payload {payload}: all known {settled:?}; waiting {waiting:?} (each round {} status + {} start calls); all new {fresh:?} holding {} MiB at once; all bad {bad:?}",
                calls.0 / 5,
                calls.1 / 5,
                held / (1024 * 1024)
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn measure_the_status_question() {
    let folder = Shared::with(2_000, 2_000);
    let system = crate::vault_cloud::ubiquity();
    let paths: Vec<PathBuf> = folder.ids.iter().map(|id| folder.path(id)).collect();
    let ask = typical(|| assert!(paths.iter().all(|path| !system.downloading(path))));
    let start = typical(|| paths.iter().for_each(|path| system.start_download(path)));
    println!("MEASURED outside iCloud, 2000 files: status {ask:?}, start download {start:?}");
}
