use std::collections::BTreeMap;

use ardia_sync::file_exchange::{
    Ledger, OpenedThisLaunch, Receipt, Round, Shown, copies_in, sendable_file, unread,
};
use ardia_sync::keys::KeyStore;
use ardia_sync::keys::share_code::ShareKey;
use ardia_sync::local_files::LocalFiles;
use ardia_sync::vault::{BlobRead, Vault};
use sha2::{Digest, Sha256};

use super::bindings::Ref;
use super::*;

mod ledgers;
pub(crate) use ledgers::FileSharing;
use ledgers::{Entry, Make, account, settle_files, vault_in};

const FILES_FOLDER: &str = ".ardia-files";
const FILES: &str = "share";
const RECORDS: &str = "share-records";
const RECORD_BYTES: u64 = 1000;
const MOST_RECEIVED: usize = 100;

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

impl SharedFolders {
    pub fn share_key(&self, profile: &ProfileId, key: &str) -> Option<ShareKey> {
        self.files
            .current_key(&account(&(profile.as_str().to_owned(), key.to_owned())))
    }

    pub fn share_key_or_new(&self, profile: &ProfileId, key: &str) -> Option<ShareKey> {
        let account = account(&(profile.as_str().to_owned(), key.to_owned()));
        let share = self.files.key_or_new(&account);
        self.schedule(profile, key, Duration::ZERO);
        share
    }

    pub fn use_share_key(&self, profile: &ProfileId, key: &str, share: &ShareKey) -> bool {
        let account = account(&(profile.as_str().to_owned(), key.to_owned()));
        let saved = self.files.replace_key(&account, share);
        self.withdraw_soon();
        self.schedule(profile, key, Duration::ZERO);
        saved
    }

    pub(super) fn stop_sharing_files(&self, r: &Ref) {
        self.files.stop(account(r));
        self.withdraw_soon();
    }

    pub(super) fn exchange_files(&self, r: &Ref, folder: &Folder, group: &GroupId) {
        let account = account(r);
        let (change, before) = {
            let exchange = self.files.exchange.lock();
            let ledger = exchange.entries.get(&account).map(|e| e.ledger.clone());
            (exchange.change(&account), ledger.unwrap_or_default())
        };
        let Some(share) = self.files.current_key(&account) else {
            return;
        };
        let (path, identity, ubiquity) = (&folder.path, folder.identity, self.ubiquity.clone());
        let Ok(Some(vault)) = vault_in(path, identity, &share, ubiquity, Make::IfMissing) else {
            return;
        };
        let mut ledger = before.clone();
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
            self.receive_files(
                &mut ledger,
                &mut round,
                &recorded,
                group,
                (&account, change),
            );
        }
        if ledger == before {
            return self.files.save_if_owed();
        }
        let entry = Entry::new(folder, ledger);
        let changed = {
            let mut exchange = self.files.exchange.lock();
            let changed = exchange.change(&account) != change;
            if !changed {
                exchange.entries.insert(account, entry.clone());
            }
            changed
        };
        if changed {
            self.files.set_aside(&share, entry);
            self.withdraw_soon();
        } else {
            self.files.save();
        }
    }

    fn receive_files(
        &self,
        ledger: &mut Ledger,
        round: &mut Round,
        recorded: &HashSet<String>,
        group: &GroupId,
        (account, change): (&str, u64),
    ) {
        let now = ardia_state::store::now_ms();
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
        let members = state.groups.get(group).into_iter().flat_map(|g| &g.tab_ids);
        let open = copies_in(members.filter_map(|id| state.tabs.get(id)));
        let settled = ledger.receive(round, FILES, records, &open, |record, url| {
            let (group, name, url) = (group.clone(), record.name.clone(), url.to_owned());
            let (files, account) = (self.files.clone(), account.to_owned());
            self.with_store(move |store, _| {
                files.exchange.lock().change(&account) == change
                    && store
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
    use super::ledgers::FILES_DOC;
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
            t.ann.folders.files.withdraw_left();
            assert!(sealed(t.shared()).is_empty());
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
        t.ann.folders.files.withdraw_left();
        assert!(sealed(t.shared()).is_empty());
        t.ann.round();
        assert_eq!(sealed(t.shared()).len(), 2);
        assert_eq!(t.ann.share().secret(), share.secret());
    }

    #[test]
    fn files_are_taken_back_once_an_unreachable_folder_returns_even_after_a_restart() {
        for restart in [false, true] {
            let mut t = team(&[]);
            t.ann.open(&t.file("a.pdf"));
            t.ann.round();
            let away = t.shared().with_extension("away");
            std::fs::rename(t.shared(), &away).unwrap();
            assert!(t.ann.folders.unbind(&profile(), &t.ann.key()));
            if !restart {
                t.ann.folders.files.withdraw_left();
            }
            if restart {
                let store = t.ann.store.clone();
                t.ann.folders = SharedFolders::new(t.ann.data.path(), true, store, Weak::new());
            }
            t.ann.folders.files.withdraw_left();
            assert!(t.ann.folders.files.owes_withdrawals());
            std::fs::rename(&away, t.shared()).unwrap();
            assert_eq!(sealed(t.shared()).len(), 2);
            t.ann.folders.files.withdraw_left();
            assert!(sealed(t.shared()).is_empty(), "restart={restart}");
            assert!(!t.ann.folders.files.owes_withdrawals());
        }
    }

    #[test]
    fn two_first_codes_made_at_once_are_the_same_code() {
        let t = team(&[]);
        let (bo, key) = (&t.bo.folders, t.bo.key());
        let made = std::thread::scope(|scope| {
            let makers =
                [(); 8].map(|()| scope.spawn(|| bo.share_key_or_new(&profile(), &key).unwrap()));
            makers.map(|maker| maker.join().unwrap())
        });
        for share in &made {
            assert_eq!(share.secret(), t.bo.share().secret());
        }
    }

    #[test]
    fn a_list_that_was_not_saved_is_saved_by_a_later_quiet_round() {
        let t = team(&[]);
        let list = t.ann.data.path().join(FILES_DOC);
        std::fs::remove_file(&list).unwrap();
        std::fs::create_dir_all(list.join("in-the-way")).unwrap();
        t.ann.open(&t.file("a.pdf"));
        t.ann.round();
        assert!(list.is_dir());
        std::fs::remove_dir_all(&list).unwrap();
        t.ann.round();
        assert!(list.is_file());
    }

    #[test]
    fn a_file_reaches_every_folder_bound_to_the_same_directory() {
        let t = team(&[]);
        t.join();
        let s = t.bo.store.snapshot();
        let window = s.groups[&t.bo.group].window_id.clone();
        let other = shared_group(&t.bo.store, &window, &[]);
        let key = t.bo.store.snapshot().groups[&other].pin_key().to_owned();
        let made = Some(t.made.identity);
        assert!(t.bo.folders.bind(&profile(), &key, &t.made.path, made));
        assert!(t.bo.folders.use_share_key(&profile(), &key, &t.ann.share()));
        t.ann.open(&t.file("a.pdf"));
        t.ann.round();
        t.bo.round();
        t.bo.folders.round(&profile(), &key);
        let s = t.bo.store.snapshot();
        for group in [&t.bo.group, &other] {
            let tabs = s.groups[group].tab_ids.iter().map(|id| &s.tabs[id]);
            assert_eq!(copies_in(tabs).len(), 1);
        }
    }

    #[test]
    fn a_round_that_began_before_a_stop_opens_nothing() {
        let t = team(&[]);
        t.join();
        t.ann.open(&t.file("a.pdf"));
        t.ann.round();
        let account = account(&(profile().as_str().to_owned(), t.bo.key()));
        let (path, identity) = (&t.made.path, Some(t.made.identity));
        let ubiquity = t.bo.folders.ubiquity.clone();
        let Ok(Some(vault)) = vault_in(path, identity, &t.bo.share(), ubiquity, Make::Never) else {
            panic!("the vault is there");
        };
        let recorded = vault.blob_ids(RECORDS).unwrap();
        let began = t.bo.folders.files.exchange.lock().change(&account);
        for (change, opened) in [(began + 1, 0), (began, 1)] {
            let mut round = Round::new(LocalFiles {
                vault: &vault,
                data_dir: t.bo.data.path(),
                home: None,
            });
            let (mut ledger, group) = (Ledger::default(), &t.bo.group);
            let at = (account.as_str(), change);
            t.bo.folders
                .receive_files(&mut ledger, &mut round, &recorded, group, at);
            assert_eq!(t.bo.copies().len(), opened);
        }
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
