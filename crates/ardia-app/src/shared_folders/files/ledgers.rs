use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use super::*;

pub(super) const FILES_DOC: &str = "shared-files.json";
const LEFT: &str = "share-left-";
const LEFT_KEPT_MS: i64 = 30 * 86_400_000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Entry {
    path: String,
    identity: Option<(i64, i64)>,
    pub(super) ledger: Ledger,
    stopped_at: i64,
}

impl Entry {
    pub(super) fn new(folder: &Folder, ledger: Ledger) -> Entry {
        Entry {
            path: folder.path.clone(),
            identity: folder.identity.map(|id| (id.device, id.inode)),
            ledger,
            stopped_at: 0,
        }
    }

    fn identity(&self) -> Option<Identity> {
        self.identity
            .map(|(device, inode)| Identity { device, inode })
    }
}

#[derive(Default)]
pub(super) struct Exchange {
    pub(super) entries: BTreeMap<String, Entry>,
    pub(super) opened: HashMap<String, OpenedThisLaunch>,
    changes: HashMap<String, u64>,
    stopped: Vec<(String, Option<Entry>)>,
}

impl Exchange {
    fn take(&mut self, account: &str) -> Option<Entry> {
        *self.changes.entry(account.to_owned()).or_default() += 1;
        self.opened.remove(account);
        self.entries.remove(account)
    }

    pub(super) fn change(&self, account: &str) -> u64 {
        self.changes.get(account).copied().unwrap_or_default()
    }
}

pub(crate) struct FileSharing {
    keys: Box<dyn KeyStore>,
    key_change: Mutex<()>,
    withdrawing: Mutex<()>,
    saving: Mutex<()>,
    unsaved: AtomicBool,
    pub(super) exchange: Mutex<Exchange>,
    pub(crate) home: Mutex<Option<PathBuf>>,
    data_dir: PathBuf,
    store: Arc<BrowserStore>,
    ubiquity: Arc<dyn crate::sync_engine::vault::Ubiquity>,
}

impl FileSharing {
    pub(crate) fn new(
        data_dir: &Path,
        scratch: bool,
        store: Arc<BrowserStore>,
        folders: &HashMap<Ref, Folder>,
    ) -> Arc<FileSharing> {
        let saved: BTreeMap<String, Entry> = std::fs::read(data_dir.join(FILES_DOC))
            .ok()
            .and_then(|saved| serde_json::from_slice(&saved).ok())
            .unwrap_or_default();
        let bound: HashSet<String> = folders.keys().map(account).collect();
        let (entries, unbound): (BTreeMap<_, _>, BTreeMap<_, _>) = saved
            .into_iter()
            .partition(|(name, _)| name.starts_with(LEFT) || bound.contains(name));
        let stopped = unbound.into_iter().map(|(name, e)| (name, Some(e)));
        Arc::new(FileSharing {
            keys: crate::sync_engine::keys::store_for(data_dir, scratch),
            key_change: Mutex::new(()),
            withdrawing: Mutex::new(()),
            saving: Mutex::new(()),
            unsaved: AtomicBool::new(false),
            exchange: Mutex::new(Exchange {
                entries,
                stopped: stopped.collect(),
                ..Exchange::default()
            }),
            home: Mutex::new(std::env::home_dir()),
            data_dir: data_dir.to_path_buf(),
            store,
            ubiquity: crate::sync_engine::vault::ubiquity(),
        })
    }

    fn load(&self, account: &str) -> Option<ShareKey> {
        ShareKey::from_secret(&self.keys.load(account)?)
    }

    pub(super) fn current_key(&self, account: &str) -> Option<ShareKey> {
        let _change = self.key_change.lock();
        self.set_stopped_aside();
        self.load(account)
    }

    pub(super) fn key_or_new(&self, account: &str) -> Option<ShareKey> {
        let _change = self.key_change.lock();
        self.set_stopped_aside();
        self.load(account)
            .or_else(|| ShareKey::random().filter(|made| self.keys.save(made.secret(), account)))
    }

    pub(super) fn replace_key(&self, account: &str, share: &ShareKey) -> bool {
        let _change = self.key_change.lock();
        self.set_stopped_aside();
        let now = self.load(account);
        if now
            .as_ref()
            .is_some_and(|now| now.secret() == share.secret())
        {
            return true;
        }
        let entry = self.exchange.lock().entries.get(account).cloned();
        let left = now
            .zip(entry)
            .map(|(old, entry)| self.set_aside(&old, entry));
        if left == Some(None) || !self.keys.save(share.secret(), account) {
            if let Some(name) = left.flatten() {
                self.drop_left(&name);
            }
            return false;
        }
        self.exchange.lock().take(account);
        self.save();
        true
    }

    pub(super) fn stop(&self, account: String) {
        let mut exchange = self.exchange.lock();
        let entry = exchange.take(&account);
        exchange.stopped.push((account, entry));
    }

    pub(super) fn set_aside(&self, share: &ShareKey, mut entry: Entry) -> Option<String> {
        let id = ardia_state::sync_engine::sync_core::new_file_id().ok()?;
        let name = format!("{LEFT}{id}");
        if !self.keys.save(share.secret(), &name) {
            return None;
        }
        entry.stopped_at = ardia_state::store::now_ms();
        self.exchange.lock().entries.insert(name.clone(), entry);
        self.save();
        Some(name)
    }

    fn drop_left(&self, name: &str) {
        self.exchange.lock().entries.remove(name);
        self.save();
        self.keys.delete(name);
    }

    fn set_stopped_aside(&self) {
        let stopped = std::mem::take(&mut self.exchange.lock().stopped);
        for (account, entry) in stopped {
            if let Some((share, entry)) = self.load(&account).zip(entry)
                && self.set_aside(&share, entry.clone()).is_none()
            {
                log::warn!("[shared-folders] a stopped folder's files are taken back later");
                self.exchange.lock().stopped.push((account, Some(entry)));
                continue;
            }
            self.keys.delete(&account);
        }
    }

    pub(crate) fn owes_withdrawals(&self) -> bool {
        let exchange = self.exchange.lock();
        !exchange.stopped.is_empty() || exchange.entries.keys().any(|name| name.starts_with(LEFT))
    }

    pub(crate) fn withdraw_left(&self) {
        let _one = self.withdrawing.lock();
        let left: Vec<(String, Entry)> = {
            let _change = self.key_change.lock();
            self.set_stopped_aside();
            let exchange = self.exchange.lock();
            let left = exchange.entries.iter().filter(|(n, _)| n.starts_with(LEFT));
            left.map(|(n, e)| (n.clone(), e.clone())).collect()
        };
        for (name, mut entry) in left {
            let share = match self.keys.lookup(&name) {
                Ok(secret) => secret.and_then(|secret| ShareKey::from_secret(&secret)),
                Err(_) => continue,
            };
            let expired = ardia_state::store::now_ms() - entry.stopped_at > LEFT_KEPT_MS;
            let done = share.is_none_or(|share| self.withdraw(&mut entry, &share));
            if done || expired {
                self.drop_left(&name);
            } else {
                self.exchange.lock().entries.insert(name, entry);
            }
        }
    }

    fn withdraw(&self, entry: &mut Entry, share: &ShareKey) -> bool {
        let ubiquity = self.ubiquity.clone();
        let vault = match vault_in(&entry.path, entry.identity(), share, ubiquity, Make::Never) {
            Ok(Some(vault)) => vault,
            Ok(None) => return true,
            Err(Unreachable) => return false,
        };
        let mut round = Round::new(LocalFiles {
            vault: &vault,
            data_dir: &self.data_dir,
            home: None,
        });
        settle_files(&mut entry.ledger, &mut round, Shown::default());
        entry.ledger = std::mem::take(&mut entry.ledger).only_withdrawn();
        entry.ledger.is_empty()
    }

    pub(super) fn save_if_owed(&self) {
        if self.unsaved.load(Ordering::Acquire) {
            self.save();
        }
    }

    pub(super) fn save(&self) {
        let target = self.data_dir.join(FILES_DOC);
        let written = self.store.write_fenced(|| {
            let _saving = self.saving.lock();
            let bytes = serde_json::to_vec(&self.exchange.lock().entries);
            let bytes = bytes.map_err(std::io::Error::other)?;
            let options = ardia_fs::durable::Options::PLAIN.private();
            ardia_fs::durable::replace(&target, &bytes, options)
        });
        self.unsaved.store(written.is_err(), Ordering::Release);
        if let Err(problem) = written {
            log::warn!("the shared files list wasn't saved: {problem}");
        }
    }
}

pub(super) fn account((profile, key): &Ref) -> String {
    let digest = Sha256::digest(format!("{profile}\n{key}"));
    let short: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("share-{short}")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Make {
    IfMissing,
    Never,
}

pub(super) struct Unreachable;

pub(super) fn vault_in(
    path: &str,
    identity: Option<Identity>,
    share: &ShareKey,
    ubiquity: Arc<dyn crate::sync_engine::vault::Ubiquity>,
    make: Make,
) -> Result<Option<Vault>, Unreachable> {
    open_root(path, identity).map_err(|_| Unreachable)?;
    let place = Path::new(path).join(FILES_FOLDER);
    match std::fs::symlink_metadata(&place) {
        Ok(found) if found.is_dir() => {}
        Err(problem) if problem.kind() == std::io::ErrorKind::NotFound => {
            if make == Make::Never {
                return Ok(None);
            }
            std::fs::create_dir(&place).map_err(|_| Unreachable)?;
        }
        _ => return Err(Unreachable),
    }
    let vault = Vault::new(&place, Arc::new(share.keys()), ubiquity);
    if vault.chain_exists() {
        return Ok(Some(vault));
    }
    if make == Make::Never {
        return Ok(None);
    }
    vault.create_chain().map_err(|_| Unreachable)?;
    Ok(Some(vault))
}

pub(super) fn settle_files(ledger: &mut Ledger, round: &mut Round, shown: Shown) -> Vec<String> {
    let too_large = ledger.send(round, FILES, "", shown);
    let withdrawn = ledger.withdrawn();
    if !withdrawn.is_empty() && round.files.vault.remove_blobs(RECORDS, &withdrawn).is_ok() {
        ledger.remove_withdrawn(&round.files, FILES, |_| true);
    }
    too_large
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeroize::Zeroizing;

    struct Full(ardia_sync::keys::FileKeyStore, AtomicBool);

    impl KeyStore for Full {
        fn lookup(&self, account: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            self.0.lookup(account)
        }

        fn save(&self, secret: &[u8], account: &str) -> bool {
            !self.1.load(Ordering::Acquire) && self.0.save(secret, account)
        }

        fn reachable(&self, account: &str) -> bool {
            self.0.reachable(account)
        }

        fn delete(&self, account: &str) {
            self.0.delete(account);
        }
    }

    #[test]
    fn a_code_that_cannot_be_saved_changes_nothing() {
        let data = tempfile::tempdir().unwrap();
        let (store, _) = super::super::super::bindings::group_tests::mac("full");
        let mut files = FileSharing::new(data.path(), true, store, &HashMap::new());
        let keys = Full(
            ardia_sync::keys::FileKeyStore::new(data.path()),
            AtomicBool::new(false),
        );
        assert!(keys.1.load(Ordering::Acquire) || keys.save(&[7; 16], "share-one"));
        keys.1.store(true, Ordering::Release);
        Arc::get_mut(&mut files).unwrap().keys = Box::new(keys);
        let entry = Entry {
            path: "/shared".into(),
            ..Entry::default()
        };
        let name = "share-one".to_owned();
        files.exchange.lock().entries.insert(name.clone(), entry);
        assert!(!files.replace_key(&name, &ShareKey::random().unwrap()));
        assert_eq!(files.load(&name).unwrap().secret(), [7; 16]);
        let exchange = files.exchange.lock();
        assert_eq!(exchange.entries.keys().collect::<Vec<_>>(), [&name]);
        assert_eq!(exchange.change(&name), 0);
    }
}
