use std::collections::BTreeSet;
use std::sync::Arc;

use ardia_state::sync_engine::sync_core::{SyncKeys, vault as core_vault};
use ardia_state::sync_engine::{Listing, Transport};

use super::*;
use crate::sync_folder::{FolderPatience, SyncFolder};
use crate::vault::{PlainFolders, TIMED_OUT_READS, Vault};

const SCOPE: &str = "app";

struct Synced {
    dir: tempfile::TempDir,
    keys: Arc<SyncKeys>,
    patience: Arc<FolderPatience>,
}

impl Synced {
    fn new() -> Synced {
        let synced = Synced {
            dir: tempfile::tempdir().unwrap(),
            keys: Arc::new(SyncKeys::new(&[7u8; 32])),
            patience: FolderPatience::new(Arc::default()),
        };
        synced.vault().create_chain().unwrap();
        synced
    }

    fn vault(&self) -> Vault {
        Vault::new(self.dir.path(), self.keys.clone(), Arc::new(PlainFolders))
    }

    fn round_with(&self, vault: Vault) -> Listing {
        let folder = SyncFolder::new(vault, &self.patience);
        folder.read(SCOPE, &[]).unwrap()
    }

    fn round(&self) -> Listing {
        self.round_with(self.vault())
    }

    fn round_without_reading(&self, id: &str) -> bool {
        TIMED_OUT_READS.lock().insert(id.to_owned());
        let listing = self.round();
        TIMED_OUT_READS.lock().remove(id);
        assert_eq!(listing.present, [id]);
        assert_eq!(listing.damaged.len() + listing.pending.len(), 1);
        listing.pending.is_empty()
    }

    fn path(&self, id: &str) -> PathBuf {
        let scope = self.vault().chain_path().join(self.keys.scope_tag(SCOPE));
        scope.join(core_vault::file_name(id))
    }

    fn bad_file(&self) -> (String, Vec<u8>) {
        let id = self.vault().write(SCOPE, "hello").unwrap();
        let good = std::fs::read(self.path(&id)).unwrap();
        let mut bad = good.clone();
        *bad.last_mut().unwrap() ^= 1;
        std::fs::write(self.path(&id), bad).unwrap();
        (id, good)
    }
}

fn opened(listing: &Listing) -> BTreeSet<&str> {
    listing
        .files
        .iter()
        .map(|(_, text)| text.as_str())
        .collect()
}

#[test]
fn a_file_that_does_not_open_is_read_again_only_after_a_while() {
    let synced = Synced::new();
    let (id, _) = synced.bad_file();
    assert!(!synced.round_without_reading(&id), "never read before");
    assert_eq!(synced.round().damaged.len(), 1);
    for _ in 0..3 {
        assert!(synced.round_without_reading(&id));
    }
    let almost = READ_AGAIN_AFTER - Duration::from_secs(60);
    synced.patience.rejected().pass(almost);
    assert!(synced.round_without_reading(&id));
    synced.patience.rejected().pass(Duration::from_secs(60));
    assert!(!synced.round_without_reading(&id));
}

#[test]
fn a_bad_file_that_changes_is_read_in_the_next_round() {
    let synced = Synced::new();
    let (id, good) = synced.bad_file();
    assert_eq!(synced.round().damaged.len(), 1);
    assert!(synced.round_without_reading(&id));
    let repaired = synced.dir.path().join("repaired");
    std::fs::write(&repaired, good).unwrap();
    let later = SystemTime::now() + Duration::from_secs(5);
    let file = std::fs::File::options()
        .write(true)
        .open(&repaired)
        .unwrap();
    file.set_modified(later).unwrap();
    drop(file);
    std::fs::rename(repaired, synced.path(&id)).unwrap();
    let listing = synced.round();
    assert_eq!(opened(&listing), BTreeSet::from(["hello"]));
    assert!(listing.damaged.is_empty());
    assert!(synced.patience.rejected().folders.lock().is_empty());
}

#[test]
fn a_file_that_could_not_be_read_is_tried_in_every_round() {
    let synced = Synced::new();
    let id = synced.vault().write(SCOPE, "hello").unwrap();
    for _ in 0..2 {
        let too_big = synced.round_with(synced.vault().with_sealed_limit(10));
        assert_eq!(too_big.damaged.len(), 1);
        assert!(!synced.round_without_reading(&id));
    }
    assert_eq!(opened(&synced.round()), BTreeSet::from(["hello"]));
}

#[test]
fn a_bad_file_that_is_gone_is_forgotten() {
    let synced = Synced::new();
    let (id, _) = synced.bad_file();
    assert_eq!(synced.round().damaged.len(), 1);
    assert_eq!(synced.patience.rejected().folders.lock().len(), 1);
    std::fs::remove_file(synced.path(&id)).unwrap();
    assert_eq!(synced.round(), Listing::default());
    assert!(synced.patience.rejected().folders.lock().is_empty());
}
