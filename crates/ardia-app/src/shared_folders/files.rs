use std::collections::BTreeMap;

use ardia_sync::file_exchange::{
    Ledger, OpenedThisLaunch, Receipt, Round, Shown, sendable_file, unread,
};
use ardia_sync::keys::KeyStore;
use ardia_sync::keys::share_code::ShareKey;
use ardia_sync::local_files::LocalFiles;
use ardia_sync::vault::{BlobRead, Vault};
use sha2::{Digest, Sha256};

use super::bindings::Ref;
use super::*;

pub const FILES_DOC: &str = "shared-files.json";
const FILES_FOLDER: &str = ".ardia-files";
const FILES: &str = "share";
const RECORDS: &str = "share-records";
const RECORD_BYTES: u64 = 1000;
const MOST_RECEIVED: usize = 100;

#[derive(Default)]
struct Exchange {
    ledgers: BTreeMap<String, Ledger>,
    opened: HashMap<String, OpenedThisLaunch>,
    changes: HashMap<String, u64>,
}

impl Exchange {
    fn take(&mut self, account: &str) -> Option<Ledger> {
        *self.changes.entry(account.to_owned()).or_default() += 1;
        self.opened.remove(account);
        self.ledgers.remove(account)
    }

    fn change(&self, account: &str) -> u64 {
        self.changes.get(account).copied().unwrap_or_default()
    }
}

struct Stopped {
    account: String,
    folder: Option<Folder>,
    ledger: Option<Ledger>,
}

struct Leftover {
    folder: Folder,
    share: ShareKey,
    ledger: Ledger,
}

pub(crate) struct FileSharing {
    keys: Box<dyn KeyStore>,
    key_change: Mutex<()>,
    stopped: Mutex<Vec<Stopped>>,
    saving: Mutex<()>,
    exchange: Mutex<Exchange>,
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
    ) -> Arc<FileSharing> {
        let ledgers = std::fs::read(data_dir.join(FILES_DOC))
            .ok()
            .and_then(|saved| serde_json::from_slice(&saved).ok())
            .unwrap_or_default();
        Arc::new(FileSharing {
            keys: crate::sync_engine::keys::store_for(data_dir, scratch),
            key_change: Mutex::new(()),
            stopped: Mutex::new(Vec::new()),
            saving: Mutex::new(()),
            exchange: Mutex::new(Exchange {
                ledgers,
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

    fn forget_stopped(&self) -> Vec<Leftover> {
        let stopped = std::mem::take(&mut *self.stopped.lock());
        let mut left = Vec::new();
        for Stopped {
            account,
            folder,
            ledger,
        } in stopped
        {
            let share = self.load(&account);
            self.keys.delete(&account);
            if let (Some(folder), Some(share), Some(ledger)) = (folder, share, ledger) {
                left.push(Leftover {
                    folder,
                    share,
                    ledger,
                });
            }
        }
        left
    }

    fn remove(&self, left: Vec<Leftover>) {
        for Leftover {
            folder,
            share,
            mut ledger,
        } in left
        {
            if let Some(vault) = vault_in(&folder, &share, self.ubiquity.clone()) {
                let files = LocalFiles {
                    vault: &vault,
                    data_dir: &self.data_dir,
                    home: None,
                };
                settle_files(&mut ledger, &mut Round::new(files), Shown::default());
            }
        }
        self.save_ledgers();
    }

    fn remove_soon(self: &Arc<Self>, left: Vec<Leftover>) {
        let files = self.clone();
        let started = crate::counted::thread_under(
            "ardia-shared-files",
            crate::counted::token(),
            move || {
                let mut left = left;
                left.extend({
                    let _change = files.key_change.lock();
                    files.forget_stopped()
                });
                files.remove(left);
            },
        );
        if let Err(problem) = started {
            log::warn!("[shared-folders] shared files weren't taken back: {problem}");
        }
    }

    fn save_ledgers(&self) {
        let target = self.data_dir.join(FILES_DOC);
        let written = self.store.write_fenced(|| {
            let _saving = self.saving.lock();
            let bytes = serde_json::to_vec(&self.exchange.lock().ledgers);
            let bytes = bytes.map_err(std::io::Error::other)?;
            let options = ardia_fs::durable::Options::PLAIN.private();
            ardia_fs::durable::replace(&target, &bytes, options)
        });
        if let Err(problem) = written {
            log::warn!("the shared files list wasn't saved: {problem}");
        }
    }
}

fn account((profile, key): &Ref) -> String {
    let digest = Sha256::digest(format!("{profile}\n{key}"));
    let short: String = digest.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("share-{short}")
}

pub(super) fn files_shown(s: &BrowserState, group: &GroupId) -> Shown {
    let homes = s
        .groups
        .get(group)
        .into_iter()
        .flat_map(|g| &g.tab_ids)
        .filter_map(|id| s.tabs.get(id))
        .filter_map(|tab| sendable_file(tab.pin_home()));
    let shown: std::collections::BTreeSet<String> = homes.collect();
    Shown {
        held: shown.iter().cloned().collect(),
        shown,
    }
}

fn with_folder_tab(
    s: &BrowserState,
    group: &GroupId,
    name: &str,
    url: &str,
    ids: &ardia_state::IdGen,
    now: i64,
) -> Option<(BrowserState, ardia_state::TabId)> {
    let root = s.groups.get(group)?;
    let window = s.windows.get(&root.window_id)?;
    let blank = |id: &ardia_state::TabId| {
        root.tab_ids.contains(id)
            && !window.active_tab_ids.values().any(|active| active == id)
            && s.tabs
                .get(id)
                .is_some_and(|t| !t.page.has_page() && t.url == sf::EMPTY_FOLDER_URL)
    };
    let id = ardia_state::TabId::from(ids.next("t"));
    let (window_id, profile) = (root.window_id.clone(), root.profile_id.clone());
    let mut tab = ardia_state::tabs::Tab::new(id.clone(), window_id.clone(), profile, url, now);
    tab.zoom = s.settings.page_zoom();
    tab.title = name.to_owned();
    tab.custom_title = Some(name.to_owned());
    tab.page = ardia_state::model::TabPage::ASLEEP;
    tab.pinned_url = Some(url.to_owned()).filter(|url| url != sf::EMPTY_FOLDER_URL);
    let last = window
        .tab_ids
        .iter()
        .rposition(|member| root.tab_ids.contains(member))?;
    let mut order = window.tab_ids.clone();
    order.insert(last + 1, id.clone());
    order.retain(|member| !blank(member));
    let mut next = s.clone();
    let tabs = Arc::make_mut(&mut next.tabs);
    for member in root.tab_ids.iter().filter(|member| blank(member)) {
        tabs.shift_remove(member);
    }
    tabs.insert(id.clone(), Arc::new(tab));
    let mut groups = (*next.groups).clone();
    let mut grown = (**root).clone();
    grown.tab_ids.retain(|member| !blank(member));
    grown.tab_ids.push(id.clone());
    groups.insert(group.clone(), Arc::new(grown));
    let mut groups = ardia_state::groups::nest_groups(&groups);
    let arranged = ardia_state::state::order_sections(&order, tabs, &groups);
    ardia_state::groups::sync_group_order(&mut groups, &window_id, &arranged);
    let mut shown = (**window).clone();
    shown.tab_ids = arranged;
    Arc::make_mut(&mut next.windows).insert(window_id, Arc::new(shown));
    next.groups = Arc::new(groups);
    Some((next, id))
}

fn padded(record: &Value) -> Vec<u8> {
    let mut text = record.to_string().into_bytes();
    let whole = usize::try_from(RECORD_BYTES).unwrap_or(text.len());
    text.resize(whole.max(text.len()), b' ');
    text
}

fn vault_in(
    folder: &Folder,
    share: &ShareKey,
    ubiquity: Arc<dyn crate::sync_engine::vault::Ubiquity>,
) -> Option<Vault> {
    open_root(&folder.path, folder.identity).ok()?;
    let place = Path::new(&folder.path).join(FILES_FOLDER);
    match std::fs::symlink_metadata(&place) {
        Ok(found) if !found.is_dir() => return None,
        Err(problem) if problem.kind() != std::io::ErrorKind::NotFound => return None,
        Err(_) => std::fs::create_dir(&place).ok()?,
        Ok(_) => {}
    }
    let vault = Vault::new(&place, Arc::new(share.keys()), ubiquity);
    (vault.chain_exists() || vault.create_chain().is_ok()).then_some(vault)
}

fn settle_files(ledger: &mut Ledger, round: &mut Round, shown: Shown) -> Vec<String> {
    let too_large = ledger.send(round, FILES, "", shown);
    let withdrawn = ledger.withdrawn();
    if !withdrawn.is_empty() && round.files.vault.remove_blobs(RECORDS, &withdrawn).is_ok() {
        ledger.remove_withdrawn(&round.files, FILES, |_| true);
    }
    too_large
}

impl SharedFolders {
    pub fn share_key(&self, profile: &ProfileId, key: &str) -> Option<ShareKey> {
        self.current_key(&account(&(profile.as_str().to_owned(), key.to_owned())))
    }

    fn current_key(&self, account: &str) -> Option<ShareKey> {
        let (share, left) = {
            let _change = self.files.key_change.lock();
            let left = self.files.forget_stopped();
            (self.files.load(account), left)
        };
        if !left.is_empty() {
            self.files.remove_soon(left);
        }
        share
    }

    pub fn use_share_key(&self, profile: &ProfileId, key: &str, share: &ShareKey) -> bool {
        let r = (profile.as_str().to_owned(), key.to_owned());
        let account = account(&r);
        let (saved, left) = {
            let _change = self.files.key_change.lock();
            let mut left = self.files.forget_stopped();
            let now = self.files.load(&account);
            let same = now
                .as_ref()
                .is_some_and(|now| now.secret() == share.secret());
            if !same {
                let ledger = self.files.exchange.lock().take(&account);
                let folder = self.folders.lock().get(&r).cloned();
                if let (Some(folder), Some(share), Some(ledger)) = (folder, now, ledger) {
                    left.push(Leftover {
                        folder,
                        share,
                        ledger,
                    });
                }
            }
            (same || self.files.keys.save(share.secret(), &account), left)
        };
        if !left.is_empty() {
            self.files.remove_soon(left);
        }
        self.schedule(profile, key, Duration::ZERO);
        saved
    }

    pub(super) fn stop_sharing_files(&self, r: &Ref) {
        let account = account(r);
        let stopped = Stopped {
            folder: self.folders.lock().get(r).cloned(),
            ledger: self.files.exchange.lock().take(&account),
            account,
        };
        self.files.stopped.lock().push(stopped);
        self.files.remove_soon(Vec::new());
    }

    pub(super) fn exchange_files(&self, r: &Ref, folder: &Folder, group: &GroupId) {
        let account = account(r);
        let (change, before) = {
            let exchange = self.files.exchange.lock();
            let ledger = exchange.ledgers.get(&account).cloned();
            (exchange.change(&account), ledger.unwrap_or_default())
        };
        let Some(share) = self.current_key(&account) else {
            return;
        };
        let Some(vault) = vault_in(folder, &share, self.ubiquity.clone()) else {
            return;
        };
        let mut ledger = before.clone();
        let now = ardia_state::store::now_ms();
        let state = self.store.snapshot();
        {
            let mut exchange = self.files.exchange.lock();
            let opened = exchange.opened.entry(account.clone()).or_default();
            ledger.redeliver_unsaved(opened, &state);
        }
        let mut round = Round::new(LocalFiles {
            vault: &vault,
            data_dir: &self.data_dir,
            home: self.files.home.lock().clone(),
        });
        for name in settle_files(&mut ledger, &mut round, files_shown(&state, group)) {
            self.say_too_large(group, &name);
        }
        if let Some(recorded) = vault.blob_ids(RECORDS) {
            for sent in ledger.sent.values().filter(|s| !recorded.contains(&s.blob)) {
                if let Err(problem) = vault.write_blob(RECORDS, &sent.blob, &padded(&sent.record)) {
                    log::warn!("[shared-folders] a file's record wasn't written: {problem:?}");
                }
            }
            self.receive_files(&mut ledger, &mut round, &recorded, group, &account, now);
        }
        if ledger == before {
            return;
        }
        let changed = {
            let mut exchange = self.files.exchange.lock();
            let changed = exchange.change(&account) != change;
            if !changed {
                exchange.ledgers.insert(account, ledger.clone());
            }
            changed
        };
        if changed {
            let folder = folder.clone();
            self.files.remove(vec![Leftover {
                folder,
                share,
                ledger,
            }]);
        } else {
            self.files.save_ledgers();
        }
    }

    fn receive_files(
        &self,
        ledger: &mut Ledger,
        round: &mut Round,
        recorded: &HashSet<String>,
        group: &GroupId,
        account: &str,
        now: i64,
    ) {
        let ended = ledger.take_ended(|blob| recorded.contains(blob));
        if !ended.is_empty() && !self.close_unread(group, &ended) {
            ledger.received.extend(ended);
        }
        let room = MOST_RECEIVED.saturating_sub(ledger.received.len());
        let arrived: Vec<(String, Value)> = recorded
            .iter()
            .filter(|blob| !ledger.owns(blob) && !ledger.received.contains_key(*blob))
            .take(room)
            .filter_map(
                |blob| match round.files.vault.read_blob(RECORDS, blob, RECORD_BYTES) {
                    BlobRead::Opened(bytes) => {
                        Some((blob.clone(), serde_json::from_slice(&bytes).ok()?))
                    }
                    BlobRead::Waiting | BlobRead::Refused => None,
                },
            )
            .collect();
        let state = self.store.snapshot();
        let records = arrived.iter().map(|(blob, value)| (blob.as_str(), value));
        let settled = ledger.receive(round, FILES, records, &state, now, |record, url| {
            let (group, name, url) = (group.clone(), record.name.clone(), url.to_owned());
            self.with_store(move |store, _| {
                store
                    .edit(|s| with_folder_tab(s, &group, &name, &url, store.ids(), now))
                    .is_some()
            })
            .unwrap_or(false)
        });
        let mut exchange = self.files.exchange.lock();
        let opened = exchange.opened.entry(account.to_owned()).or_default();
        opened.note(settled, &self.store);
    }

    fn close_unread(&self, group: &GroupId, ended: &BTreeMap<String, Receipt>) -> bool {
        let (group, ended) = (group.clone(), ended.clone());
        self.with_store(move |store, dispatch| {
            let s = store.snapshot();
            let Some(folder) = s.groups.get(&group) else {
                return;
            };
            let tabs: Vec<_> = folder
                .tab_ids
                .iter()
                .filter(|id| s.tabs.get(*id).is_some_and(|tab| unread(tab, &ended)))
                .cloned()
                .collect();
            if tabs.len() == folder.tab_ids.len() {
                let now = ardia_state::store::now_ms();
                store.edit(|s| {
                    let (name, url) = (sf::EMPTY_FOLDER_TITLE, sf::EMPTY_FOLDER_URL);
                    with_folder_tab(s, &group, name, url, store.ids(), now)
                });
            }
            if !tabs.is_empty() {
                dispatch(Action::CloseSyncedTabs { tabs });
            }
        })
        .is_some()
    }

    fn say_too_large(&self, group: &GroupId, name: &str) {
        let now = ardia_state::store::now_ms();
        let Some(window) = self
            .store
            .snapshot()
            .groups
            .get(group)
            .map(|g| g.window_id.clone())
        else {
            return;
        };
        let toast = ardia_state::windows::Toast {
            id: ardia_state::windows::next_toast_id(),
            kind: ardia_state::windows::ToastKind::Info,
            message: format!(
                "“{name}” Isn’t Shared\nFiles over 25 MB stay on this {}.",
                ardia_state::platform_copy::COMPUTER
            ),
            action: None,
            icon: None,
            created_at: now,
            expires_at: Some(now + ardia_state::windows::TOAST_ACTION_MS),
        };
        self.with_store(move |_, dispatch| dispatch(Action::PushToast { window, toast }));
    }
}

#[cfg(test)]
mod tests {
    use super::super::bindings::group_tests::{mac, shared_group};
    use super::*;
    use ardia_state::TabId;
    use tempfile::TempDir;

    const PDF: &[u8] = b"%PDF-1.7 only for this folder";

    struct Person {
        data: TempDir,
        store: Arc<BrowserStore>,
        group: GroupId,
        folders: Arc<SharedFolders>,
    }

    fn profile() -> ProfileId {
        ProfileId::new("default")
    }

    impl Person {
        fn new(name: &str, made: &Resolved, home: &Path, links: &[(&str, &str)]) -> Person {
            let data = tempfile::tempdir().unwrap();
            let (store, window) = mac(name);
            let group = shared_group(&store, &window, links);
            let folders = SharedFolders::new(data.path(), true, store.clone(), Weak::new());
            *folders.files.home.lock() = Some(home.to_path_buf());
            let person = Person {
                data,
                store,
                group,
                folders,
            };
            let key = person.key();
            assert!(
                person
                    .folders
                    .bind(&profile(), &key, &made.path, Some(made.identity))
            );
            person
        }

        fn key(&self) -> String {
            let s = self.store.snapshot();
            s.groups[&self.group].pin_key().to_owned()
        }

        fn round(&self) {
            self.folders.round(&profile(), &self.key());
        }

        fn open(&self, path: &Path) -> TabId {
            let url = url::Url::from_file_path(path).unwrap();
            let s = self.store.snapshot();
            let (next, id) =
                with_folder_tab(&s, &self.group, "mine", url.as_str(), self.store.ids(), 1)
                    .unwrap();
            self.store.replace(next);
            id
        }

        fn copies(&self) -> Vec<Arc<ardia_state::tabs::Tab>> {
            let s = self.store.snapshot();
            let members = s.groups[&self.group].tab_ids.clone();
            members
                .iter()
                .map(|id| s.tabs[id].clone())
                .filter(|t| ardia_sync::local_files::cached_blob(&t.url).is_some())
                .collect()
        }

        fn leave(&self, tab: &TabId) {
            let mut next = (*self.store.snapshot()).clone();
            let shown = Arc::make_mut(Arc::make_mut(&mut next.tabs).get_mut(tab).unwrap());
            shown.url = sf::EMPTY_FOLDER_URL.into();
            shown.pinned_url = None;
            self.store.replace(next);
        }

        fn close(&self, tab: TabId) {
            let tabs = vec![tab];
            self.store
                .dispatch(Action::CloseSyncedTabs { tabs })
                .unwrap();
        }

        fn share(&self) -> ShareKey {
            self.folders.share_key(&profile(), &self.key()).unwrap()
        }
    }

    fn sealed(shared: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut left = vec![shared.join(FILES_FOLDER)];
        while let Some(next) = left.pop() {
            for entry in std::fs::read_dir(next).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    left.push(path);
                } else {
                    found.push(path);
                }
            }
        }
        found
    }

    struct Team {
        _root: TempDir,
        home: TempDir,
        made: Resolved,
        ann: Person,
        bo: Person,
    }

    fn team(links: &[(&str, &str)]) -> Team {
        let root = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let made = create(&root.path().to_string_lossy(), None, "Team Links").unwrap();
        let ann = Person::new("ann", &made, home.path(), links);
        let bo = Person::new("bo", &made, home.path(), links);
        let share = ShareKey::random().unwrap();
        assert!(ann.folders.use_share_key(&profile(), &ann.key(), &share));
        Team {
            _root: root,
            home,
            made,
            ann,
            bo,
        }
    }

    impl Team {
        fn file(&self, name: &str) -> PathBuf {
            let path = self.home.path().join(name);
            std::fs::write(&path, PDF).unwrap();
            path
        }

        fn join(&self) {
            let code = self.ann.share().code();
            let share = ShareKey::parse(&code).unwrap();
            assert!(
                self.bo
                    .folders
                    .use_share_key(&profile(), &self.bo.key(), &share)
            );
        }

        fn shared(&self) -> &Path {
            Path::new(&self.made.path)
        }
    }

    #[test]
    fn a_file_reaches_only_a_person_with_the_code_and_leaves_with_its_tab() {
        let t = team(&[]);
        let tab = t.ann.open(&t.file("Plan 2027.pdf"));
        t.ann.round();
        t.bo.round();
        assert!(t.bo.copies().is_empty(), "no code, no file");
        let files = sealed(t.shared());
        assert_eq!(files.len(), 2);
        for file in &files {
            let bytes = std::fs::read(file).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(!text.contains("only for") && !text.contains("Plan"));
            assert!(!file.to_string_lossy().contains("Plan"));
        }

        t.join();
        t.bo.round();
        let copies = t.bo.copies();
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].custom_title.as_deref(), Some("Plan 2027.pdf"));
        let copy = url::Url::parse(&copies[0].url)
            .unwrap()
            .to_file_path()
            .unwrap();
        assert!(copy.starts_with(t.bo.data.path()));
        assert_eq!(std::fs::read(copy).unwrap(), PDF);

        for _ in 0..2 {
            t.bo.round();
            t.ann.round();
        }
        assert!(t.ann.copies().is_empty(), "it never comes back");
        assert_eq!((t.bo.copies().len(), sealed(t.shared()).len()), (1, 2));

        t.ann.leave(&tab);
        t.ann.round();
        assert!(sealed(t.shared()).is_empty());
        t.bo.round();
        assert!(t.bo.copies().is_empty());
        let s = t.bo.store.snapshot();
        let left = &s.groups[&t.bo.group].tab_ids;
        assert_eq!(left.len(), 1, "the folder itself stays");
        assert_eq!(s.tabs[&left[0]].url, sf::EMPTY_FOLDER_URL);
        assert!(t.bo.folders.bound(&profile(), &t.bo.key()).is_some());
    }

    #[test]
    fn a_dismissed_copy_stays_away_and_the_sender_keeps_the_file() {
        let t = team(&[("Docs", "https://docs.example/")]);
        t.join();
        t.ann.open(&t.file("a.pdf"));
        t.ann.round();
        t.bo.round();
        t.bo.close(t.bo.copies()[0].id.clone());
        t.bo.round();
        t.ann.round();
        t.bo.round();
        assert!(t.bo.copies().is_empty());
        assert_eq!(sealed(t.shared()).len(), 2);
    }

    #[test]
    fn a_new_code_or_a_stop_takes_this_persons_files_back() {
        for stop in [false, true] {
            let t = team(&[]);
            t.ann.open(&t.file("a.pdf"));
            t.ann.round();
            assert_eq!(sealed(t.shared()).len(), 2);
            if stop {
                assert!(t.ann.folders.unbind(&profile(), &t.ann.key()));
                assert!(t.ann.folders.share_key(&profile(), &t.ann.key()).is_none());
            } else {
                let share = ShareKey::random().unwrap();
                assert!(
                    t.ann
                        .folders
                        .use_share_key(&profile(), &t.ann.key(), &share)
                );
            }
            let deadline = Instant::now() + Duration::from_secs(20);
            while !sealed(t.shared()).is_empty() {
                assert!(Instant::now() < deadline, "stop={stop}");
                std::thread::yield_now();
            }
        }
    }

    #[test]
    fn a_code_used_right_after_a_stop_is_kept() {
        let t = team(&[]);
        t.ann.open(&t.file("a.pdf"));
        t.ann.round();
        let (profile, key) = (profile(), t.ann.key());
        assert!(t.ann.folders.unbind(&profile, &key));
        let made = Some(t.made.identity);
        assert!(t.ann.folders.bind(&profile, &key, &t.made.path, made));
        let share = ShareKey::random().unwrap();
        assert!(t.ann.folders.use_share_key(&profile, &key, &share));
        let deadline = Instant::now() + Duration::from_secs(20);
        while !sealed(t.shared()).is_empty() {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        t.ann.round();
        assert_eq!(sealed(t.shared()).len(), 2);
        assert_eq!(t.ann.share().secret(), share.secret());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_files_folder_is_never_written_through() {
        let t = team(&[]);
        let elsewhere = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), t.shared().join(FILES_FOLDER)).unwrap();
        t.ann.open(&t.file("a.pdf"));
        t.ann.round();
        assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    }
}
