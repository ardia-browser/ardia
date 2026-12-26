use std::path::{Path, PathBuf};
use std::time::Duration;

use ardia_state::actions::{Action, ProfilePatch};
use ardia_state::local_opens::opening_here;
use ardia_state::model::{PageKind, TabPin};
use ardia_state::persistence::DataDir;
use ardia_state::persistence::session::LoadOptions;
use ardia_state::tabs::Tab;
use ardia_state::{BrowserState, BrowserStore, ProfileId, TabId};
use ardia_sync_protocol::local_files::MAX_FILE_BYTES;
use tempfile::TempDir;
use url::Url;

use super::local_files::{CACHE_FOLDER, cached_blob};
use super::profile_scope;
use super::rebase_tests::create_profile;
use super::sync_folder::SyncFolder;
use super::tests::{
    Mac, add_tab, cycle, folder_files, fresh_store, open_engine, open_win, paired, tmp,
};
use super::vault::{PlainFolders, Vault};

const PDF: &[u8] = b"%PDF-1.7 the quarterly secret";

struct Pair {
    folder: TempDir,
    home: TempDir,
    a: Mac,
    b: Mac,
}

fn sync_open_tabs(mac: &Mac, profile: &ProfileId) {
    let patch = ProfilePatch {
        sync_tabs: Some(true),
        ..ProfilePatch::default()
    };
    mac.store
        .dispatch(Action::UpdateProfile {
            profile: profile.clone(),
            patch,
        })
        .unwrap();
    assert!(mac.engine.set_open_tabs_synced(profile, true));
}

fn open_here(mac: &Mac, file: &str) -> TabId {
    opening_here(&[file.to_owned()], || add_tab(mac, file))
}

fn sent_addresses(mac: &Mac) -> Vec<String> {
    let doc = mac.engine.doc.lock();
    let ledgers = doc.extra.get("localFiles").and_then(|all| all.as_object());
    let sent = ledgers
        .into_iter()
        .flat_map(|all| all.values())
        .filter_map(|ledger| ledger["sent"].as_object());
    sent.flat_map(|sent| sent.keys().cloned()).collect()
}

fn pair() -> Pair {
    let (folder, a, b) = paired();
    let home = tmp();
    for mac in [&a, &b] {
        mac.engine.hooks.lock().home = Some(home.path().to_path_buf());
        sync_open_tabs(mac, &ProfileId::new("default"));
        add_tab(mac, "https://example.com/");
    }
    cycle(&[&a, &b, &a, &b]);
    Pair { folder, home, a, b }
}

impl Pair {
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.home.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn open(&self, path: &Path) -> TabId {
        open_here(&self.a, Url::from_file_path(path).unwrap().as_str())
    }

    fn vault(&self) -> Vault {
        let keys = self.a.engine.keys().keys().unwrap();
        Vault::new(self.folder.path(), keys, std::sync::Arc::new(PlainFolders))
    }

    fn sync_folder(&self, mac: &Mac) -> SyncFolder {
        let path = self.folder.path().to_str().unwrap();
        mac.engine.vault(path).unwrap()
    }

    fn blobs(&self) -> Vec<PathBuf> {
        let name = self.vault().blob_folder_name(&scope(&self.b));
        let mut found: Vec<PathBuf> = folder_files(self.folder.path())
            .into_iter()
            .filter(|path| path.parent().unwrap().ends_with(&name))
            .collect();
        found.sort();
        found
    }
}

fn scope(mac: &Mac) -> String {
    profile_scope(&mac.engine.doc.lock().profiles["default"].sync_id)
}

fn copies(mac: &Mac) -> Vec<Tab> {
    let state = mac.store.snapshot();
    let found = state.tabs.values();
    found
        .filter(|tab| cached_blob(&tab.url).is_some())
        .map(|tab| (**tab).clone())
        .collect()
}

fn two_days_pass(data: &Path) {
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 86_400);
    for copy in folder_files(&data.join(CACHE_FOLDER)) {
        let file = std::fs::File::options().write(true).open(copy).unwrap();
        file.set_modified(then).unwrap();
    }
}

fn close(mac: &Mac, tab: TabId) {
    mac.store
        .dispatch(Action::CloseTabs {
            tabs: vec![tab],
            last_closes_window: true,
        })
        .unwrap();
}

#[test]
fn a_local_file_opens_on_the_other_device_sealed_and_without_its_path() {
    let p = pair();
    let tab = p.open(&p.file("Private Folder/Q3 Report.pdf", PDF));
    cycle(&[&p.a, &p.b]);

    let opened = copies(&p.b);
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].custom_title.as_deref(), Some("Q3 Report.pdf"));
    assert_eq!(
        opened[0].page.kind,
        PageKind::Idle,
        "it loads when selected"
    );
    let copy = Url::parse(&opened[0].url).unwrap().to_file_path().unwrap();
    assert!(copy.starts_with(p.b.data.path().join(CACHE_FOLDER)));
    assert!(!copy.to_string_lossy().contains("Report"));
    assert_eq!(std::fs::read(&copy).unwrap(), PDF);

    {
        let inner = p.b.engine.inner.lock();
        for (key, record) in &inner.scopes[&scope(&p.b)].records {
            let text = format!("{key} {}", record.v);
            assert!(
                !text.contains("Private") && !text.contains("file:/"),
                "{text}"
            );
        }
    }
    assert_eq!(p.blobs().len(), 1);
    for file in folder_files(p.folder.path()) {
        let bytes = std::fs::read(&file).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            bytes.starts_with(b"NNS1") && !text.contains("secret") && !text.contains("Q3 Report")
        );
        assert!(!file.to_string_lossy().contains("Report"));
    }

    cycle(&[&p.b, &p.a, &p.b, &p.a]);
    assert_eq!(
        (copies(&p.a).len(), copies(&p.b).len()),
        (0, 1),
        "it never echoes"
    );
    assert_eq!(p.blobs().len(), 1, "it is sent once");

    close(&p.a, tab);
    cycle(&[&p.a, &p.b]);
    assert!(p.blobs().is_empty() && copies(&p.b).is_empty());
    assert!(copy.exists(), "Reopen Closed Tab still works");
    p.b.store
        .dispatch(Action::ClearRecentlyClosed { window: None })
        .unwrap();
    cycle(&[&p.b]);
    assert!(copy.exists(), "going back to it still works for a day");
    two_days_pass(p.b.data.path());
    cycle(&[&p.b]);
    assert!(!copy.exists());
}

#[test]
fn a_copy_closed_here_stays_closed_and_leaves_the_sender_alone() {
    let p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a, &p.b]);
    close(&p.b, copies(&p.b)[0].id.clone());
    cycle(&[&p.b, &p.a, &p.b]);
    assert!(copies(&p.b).is_empty());
    assert_eq!(p.blobs().len(), 1);
}

#[test]
fn reopening_or_cleaning_up_a_tab_never_sends_its_file_again() {
    let p = pair();
    let path = p.file("a.pdf", PDF);
    let first = p.open(&path);
    cycle(&[&p.a, &p.b]);
    let sent = p.blobs();
    p.open(&path);
    close(&p.a, first);
    cycle(&[&p.a, &p.b]);
    assert_eq!(p.blobs(), sent, "another tab still shows it");
    let state = p.a.store.snapshot();
    let left = state.tabs.values().find(|t| t.url.ends_with("/a.pdf"));
    let tabs = vec![left.unwrap().id.clone()];
    p.a.store.dispatch(Action::CleanUpTabs { tabs }).unwrap();
    cycle(&[&p.a, &p.b]);
    assert_eq!(p.blobs(), sent);
    assert_eq!(copies(&p.b).len(), 1);
}

#[test]
fn a_file_both_devices_already_show_gets_no_second_copy() {
    let p = pair();
    let path = p.file("a.pdf", PDF);
    p.open(&path);
    open_here(&p.b, Url::from_file_path(&path).unwrap().as_str());
    cycle(&[&p.a, &p.b, &p.a, &p.b]);
    assert!(copies(&p.a).is_empty() && copies(&p.b).is_empty());
}

#[test]
fn files_missing_from_a_recreated_folder_are_sent_again() {
    let p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a]);
    let lost = p.blobs().remove(0);
    std::fs::remove_file(&lost).unwrap();
    cycle(&[&p.a, &p.a, &p.b]);
    assert_eq!((p.blobs().len(), copies(&p.b).len()), (1, 1));
    assert!(!lost.exists());
}

#[test]
fn a_removed_device_leaves_no_file_records_behind() {
    let p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a, &p.b]);
    let live = |mac: &Mac| {
        let inner = mac.engine.inner.lock();
        inner.scopes[&scope(mac)].visible("lfile:").len()
    };
    assert_eq!(live(&p.b), 1);
    let lost = p.a.dev_id();
    assert!(p.b.engine.remove_device(&lost));
    cycle(&[&p.b, &p.b, &p.b]);
    assert_eq!(live(&p.b), 0);
}

fn crash_and_restart(p: &mut Pair, session: BrowserState) -> TempDir {
    p.b.engine.shutdown();
    p.b.store.abandon_unsaved(Duration::from_secs(20));
    let data = tmp();
    let (store, _) = BrowserStore::open(DataDir::new(data.path()), LoadOptions::default()).unwrap();
    store.hold_saves();
    store.replace(session);
    p.b.store = std::sync::Arc::new(store);
    p.b.engine = open_engine(p.b.data.path(), p.b.store.clone(), &p.b.name);
    p.b.engine.hooks.lock().home = Some(p.home.path().to_path_buf());
    data
}

#[test]
fn a_crash_before_the_session_is_saved_delivers_the_file_again() {
    let mut p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a]);
    let session = (*p.b.store.snapshot()).clone();
    for _ in 0..3 {
        let _data = crash_and_restart(&mut p, session.clone());
        cycle(&[&p.b, &p.b]);
        assert_eq!(copies(&p.b).len(), 1);
    }
    p.b.store.abandon_unsaved(Duration::from_secs(20));
}

#[test]
fn a_copy_counts_as_delivered_only_once_its_session_is_saved() {
    let mut p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a]);
    let session = (*p.b.store.snapshot()).clone();
    let _data = crash_and_restart(&mut p, session);
    cycle(&[&p.b]);
    let saved = |p: &Pair| {
        let scope = scope(&p.b);
        let doc = p.b.engine.doc.lock();
        let ledger = &doc.extra["localFiles"][scope.as_str()]["received"];
        let (_, receipt) = ledger.as_object().unwrap().iter().next().unwrap();
        receipt["saved"].as_bool().unwrap()
    };
    cycle(&[&p.b, &p.b]);
    assert!(!saved(&p), "a failing save is no save");
    let (told, heard) = std::sync::mpsc::channel();
    p.b.store.when_session_saved(move |saved| {
        let _ = told.send(saved);
    });
    p.b.store.release_saves();
    assert_eq!(heard.recv_timeout(Duration::from_secs(20)), Ok(true));
    cycle(&[&p.b]);
    assert!(saved(&p));
}

fn second_profile(p: &Pair) -> (ProfileId, ProfileId) {
    let work = create_profile(&p.a.store, "Work");
    cycle(&[&p.a, &p.b, &p.a, &p.b]);
    let sync_id = p.a.engine.doc.lock().profiles[work.as_str()]
        .sync_id
        .clone();
    let there = p.b.engine.add_remote_profile(&sync_id).unwrap();
    for (mac, profile) in [(&p.a, &work), (&p.b, &there)] {
        sync_open_tabs(mac, profile);
        open_win(&mac.store, profile, Some("https://example.com/"));
    }
    cycle(&[&p.a, &p.b, &p.a, &p.b]);
    (work, there)
}

fn four_files_in_each_of_two_profiles(p: &Pair) -> ProfileId {
    let (work, there) = second_profile(p);
    for n in 0..4 {
        let mine = p.file(&format!("mine {n}.pdf"), PDF);
        p.open(&mine);
        let bytes = format!("%PDF-1.7 work {n}");
        let theirs = p.file(&format!("work {n}.pdf"), bytes.as_bytes());
        let theirs = String::from(Url::from_file_path(theirs).unwrap());
        opening_here(std::slice::from_ref(&theirs), || {
            open_win(&p.a.store, &work, Some(&theirs))
        });
    }
    there
}

#[test]
fn a_profile_whose_files_cant_be_saved_holds_no_other_profile_back() {
    for work_is_blocked in [false, true] {
        let p = pair();
        let work = four_files_in_each_of_two_profiles(&p);
        cycle(&[&p.a, &p.a]);
        let first = ProfileId::new("default");
        let (blocked, free) = if work_is_blocked {
            (&work, &first)
        } else {
            (&first, &work)
        };
        let sync_id = p.b.engine.doc.lock().profiles[blocked.as_str()]
            .sync_id
            .clone();
        let cache = p.b.data.path().join(CACHE_FOLDER);
        let in_the_way = cache.join(p.vault().blob_folder_name(&profile_scope(&sync_id)));
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(&in_the_way, "in the way").unwrap();
        let arrived = |profile: &ProfileId| {
            let copies = copies(&p.b);
            copies.iter().filter(|t| t.profile_id == *profile).count()
        };
        cycle(&[&p.b, &p.b]);
        assert_eq!((arrived(blocked), arrived(free)), (0, 4), "{blocked}");
        std::fs::remove_file(&in_the_way).unwrap();
        cycle(&[&p.b, &p.b]);
        assert_eq!(arrived(blocked), 4, "{blocked}");
    }
}

#[test]
fn one_cycle_sends_and_opens_four_files_over_all_profiles() {
    let p = pair();
    four_files_in_each_of_two_profiles(&p);
    cycle(&[&p.a]);
    assert_eq!(sent_addresses(&p.a).len(), 4);
    cycle(&[&p.a]);
    assert_eq!(sent_addresses(&p.a).len(), 8);
    cycle(&[&p.b]);
    assert_eq!(copies(&p.b).len(), 4);
    cycle(&[&p.b]);
    assert_eq!(copies(&p.b).len(), 8);
}

#[test]
fn a_file_the_storage_wont_delete_is_tried_again_after_the_profile_stops() {
    let p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a]);
    let blob = p.blobs().remove(0);
    let bytes = std::fs::read(&blob).unwrap();
    std::fs::remove_file(&blob).unwrap();
    std::fs::create_dir(&blob).unwrap();
    std::fs::write(blob.join("in the way"), "x").unwrap();
    assert!(
        p.a.engine
            .set_profile_synced(&ProfileId::new("default"), false)
    );
    cycle(&[&p.a, &p.a]);
    std::fs::remove_dir_all(&blob).unwrap();
    std::fs::write(&blob, bytes).unwrap();
    cycle(&[&p.a]);
    assert!(p.blobs().is_empty());
    let doc = p.a.engine.doc.lock();
    assert!(!doc.profiles["default"].extra.contains_key("retire"));
    assert!(
        !doc.extra.contains_key("localFiles") || doc.extra["localFiles"] == serde_json::json!({})
    );
}

#[test]
fn turning_a_profiles_sync_off_brings_in_no_waiting_file() {
    let p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a]);
    assert!(
        p.b.engine
            .set_profile_synced(&ProfileId::new("default"), false)
    );
    cycle(&[&p.b, &p.b]);
    assert!(copies(&p.b).is_empty());
}

#[test]
fn turning_sync_off_takes_this_devices_files_back() {
    let p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a, &p.b]);
    assert_eq!(p.blobs().len(), 1);
    let vault = p.vault();
    let sealed = vault
        .chain_path()
        .join(vault.blob_folder_name(&scope(&p.a)));
    p.a.engine.stop(false);
    assert!(folder_files(&sealed).is_empty());
}

#[test]
fn files_that_must_stay_here_are_never_written_to_the_sync_folder() {
    let p = pair();
    let inside_data = p.a.data.path().join("notes.txt");
    std::fs::write(&inside_data, "x").unwrap();
    let huge = p.file("huge.pdf", PDF);
    std::fs::File::options()
        .write(true)
        .open(&huge)
        .unwrap()
        .set_len(MAX_FILE_BYTES + 1)
        .unwrap();
    let kept = [
        p.file(".ssh/keys.txt", b"key"),
        p.file("Library/Keychains/a.txt", b"key"),
        p.file("AppData/Local/a.txt", b"key"),
        p.file("page.html", b"<script>1</script>"),
        p.file("drawing.svg", b"<svg/>"),
        p.file("fake.pdf", b"<script>1</script>"),
        p.file("binary.txt", b"a\0b"),
        p.home.path().to_path_buf(),
        inside_data,
        huge,
    ];
    #[cfg(unix)]
    {
        let link = p.home.path().join("link.pdf");
        std::os::unix::fs::symlink(p.file("real.pdf", PDF), &link).unwrap();
        let through = p.home.path().join("Docs");
        std::os::unix::fs::symlink(p.home.path().join(".ssh"), &through).unwrap();
        p.open(&link);
        p.open(&through.join("keys.txt"));
    }
    kept.iter().for_each(|path| {
        p.open(path);
    });
    for _ in 0..4 {
        cycle(&[&p.a, &p.b]);
    }
    assert!(p.blobs().is_empty() && copies(&p.b).is_empty());
    let state = p.a.store.snapshot();
    let toasts: Vec<_> = state
        .windows
        .values()
        .flat_map(|w| &w.chrome.toasts)
        .collect();
    assert_eq!(toasts.len(), 1, "only the large file is mentioned, once");
    assert!(toasts[0].message.contains("huge.pdf"));
}

#[test]
fn a_changed_swapped_or_mislabelled_file_never_opens() {
    for attack in 0..4 {
        let p = pair();
        p.open(&p.file("one.pdf", PDF));
        p.open(&p.file("two.pdf", b"%PDF-1.7 the other one here!!"));
        cycle(&[&p.a]);
        let blobs = p.blobs();
        assert_eq!(blobs.len(), 2);
        let bytes: Vec<Vec<u8>> = blobs.iter().map(|b| std::fs::read(b).unwrap()).collect();
        match attack {
            0 => {
                for (path, bytes) in blobs.iter().zip(&bytes) {
                    let mut changed = bytes.clone();
                    let last = changed.len() - 1;
                    changed[last] ^= 1;
                    std::fs::write(path, changed).unwrap();
                }
            }
            1 => {
                std::fs::write(&blobs[0], &bytes[1]).unwrap();
                std::fs::write(&blobs[1], &bytes[0]).unwrap();
            }
            2 => {
                for path in &blobs {
                    std::fs::write(path, vec![0; 9_000_000]).unwrap();
                }
            }
            _ => {
                for path in &blobs {
                    let id = path.file_stem().unwrap().to_str().unwrap();
                    let page = b"<script>alert('a local page')";
                    p.vault().write_blob(&scope(&p.a), id, page).unwrap();
                }
            }
        }
        cycle(&[&p.b, &p.b]);
        assert!(copies(&p.b).is_empty(), "attack {attack}");
        assert!(folder_files(&p.b.data.path().join(CACHE_FOLDER)).is_empty());
    }
}

#[test]
fn files_still_on_their_way_wait_and_hold_no_other_file_back() {
    let p = pair();
    for n in 0..6 {
        p.open(&p.file(&format!("{n}.pdf"), PDF));
    }
    cycle(&[&p.a, &p.a]);
    let blobs = p.blobs();
    assert_eq!(blobs.len(), 6);
    let whole = std::fs::read(&blobs[0]).unwrap();
    std::fs::remove_file(&blobs[0]).unwrap();
    let others: Vec<Vec<u8>> = blobs[1..5]
        .iter()
        .map(|b| std::fs::read(b).unwrap())
        .collect();
    std::fs::write(&blobs[1], &others[0][..700]).unwrap();
    for (path, bytes) in blobs[2..5].iter().zip(&others[1..]) {
        let mut half = bytes.clone();
        half[700..].fill(0);
        std::fs::write(path, half).unwrap();
    }
    cycle(&[&p.b, &p.b]);
    assert_eq!(copies(&p.b).len(), 1, "only the one that is whole");
    std::fs::write(&blobs[0], &whole).unwrap();
    for (path, bytes) in blobs[1..5].iter().zip(&others) {
        std::fs::write(path, bytes).unwrap();
    }
    cycle(&[&p.b, &p.b]);
    assert_eq!(copies(&p.b).len(), 6);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    SenderSyncs,
    ReceiverSyncs,
    SenderCloses,
    SenderOpens,
    ReceiverCloses,
    ReceiverReadsAndSleeps,
    FileGoesMissing,
    FileComesBack,
}

const STEPS: [Step; 8] = [
    Step::SenderSyncs,
    Step::ReceiverSyncs,
    Step::SenderCloses,
    Step::SenderOpens,
    Step::ReceiverCloses,
    Step::ReceiverReadsAndSleeps,
    Step::FileGoesMissing,
    Step::FileComesBack,
];

fn sender_tabs(p: &Pair) -> Vec<TabId> {
    let state = p.a.store.snapshot();
    let shown = state.tabs.values().filter(|t| t.url.ends_with("/a.pdf"));
    shown.map(|tab| tab.id.clone()).collect()
}

fn walk(p: &Pair, steps: &[Step]) {
    let path = p.home.path().join("a.pdf");
    p.open(&path);
    let mut away: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let (mut closed_there, mut read_there) = (false, false);
    for step in steps {
        match step {
            Step::SenderSyncs => cycle(&[&p.a]),
            Step::ReceiverSyncs => cycle(&[&p.b]),
            Step::SenderOpens => {
                p.open(&path);
            }
            Step::SenderCloses => sender_tabs(p).into_iter().for_each(|tab| close(&p.a, tab)),
            Step::ReceiverCloses => {
                for tab in copies(&p.b) {
                    close(&p.b, tab.id);
                    closed_there = true;
                }
            }
            Step::ReceiverReadsAndSleeps => {
                let mut state = (*p.b.store.snapshot()).clone();
                for tab in copies(&p.b) {
                    let mut read = tab.clone();
                    read.last_active_at += 1;
                    read.page = ardia_state::model::TabPage::ASLEEP;
                    std::sync::Arc::make_mut(&mut state.tabs)
                        .insert(tab.id, std::sync::Arc::new(read));
                    read_there = true;
                }
                p.b.store.replace(state);
            }
            Step::FileGoesMissing => {
                for blob in p.blobs() {
                    let bytes = std::fs::read(&blob).unwrap();
                    std::fs::remove_file(&blob).unwrap();
                    away.push((blob, bytes));
                }
            }
            Step::FileComesBack => {
                for (blob, bytes) in away.drain(..) {
                    std::fs::write(blob, bytes).unwrap();
                }
            }
        }
    }
    cycle(&[&p.a, &p.b, &p.a, &p.b]);
    let live: Vec<String> = {
        let inner = p.b.engine.inner.lock();
        let records = inner.scopes[&scope(&p.b)].visible("lfile:");
        records
            .keys()
            .map(|key| key["lfile:".len()..].to_owned())
            .collect()
    };
    let shown = !sender_tabs(p).is_empty();
    assert_eq!(live.len(), usize::from(shown), "{steps:?}");
    let blobs = p.blobs();
    for id in &live {
        assert!(
            blobs.iter().any(|b| b.ends_with(format!("{id}.nns"))),
            "{steps:?}"
        );
    }
    let there = copies(&p.b);
    if !read_there {
        assert!(there.len() <= usize::from(shown), "{steps:?}");
    }
    if (shown || read_there) && !closed_there {
        assert!(!there.is_empty(), "{steps:?}");
    }
    for tab in &there {
        let copy = Url::parse(&tab.url).unwrap().to_file_path().unwrap();
        assert_eq!(std::fs::read(copy).unwrap(), PDF, "{steps:?}");
    }
    let state = p.b.store.snapshot();
    let kept: std::collections::HashSet<String> = there
        .iter()
        .map(|tab| tab.url.as_str())
        .chain(state.closed.snapshots().map(|tab| tab.url.as_str()))
        .filter_map(cached_blob)
        .collect();
    two_days_pass(p.b.data.path());
    cycle(&[&p.b]);
    let cached = folder_files(&p.b.data.path().join(CACHE_FOLDER));
    assert_eq!(cached.len(), kept.len(), "{steps:?}");
    assert!(copies(&p.a).is_empty(), "{steps:?}");
}

fn does_something(steps: &[Step]) -> bool {
    steps.iter().enumerate().all(|(at, step)| {
        let before = &steps[..at];
        let needs = match step {
            Step::ReceiverCloses | Step::ReceiverReadsAndSleeps => Some(Step::ReceiverSyncs),
            Step::FileComesBack => Some(Step::FileGoesMissing),
            _ => None,
        };
        before.last() != Some(step) && needs.is_none_or(|needed| before.contains(&needed))
    })
}

fn clear(p: &Pair) {
    sender_tabs(p).into_iter().for_each(|tab| close(&p.a, tab));
    copies(&p.b).into_iter().for_each(|tab| close(&p.b, tab.id));
    for mac in [&p.a, &p.b] {
        let forget = Action::ClearRecentlyClosed { window: None };
        mac.store.dispatch(forget).unwrap();
    }
    cycle(&[&p.b]);
    two_days_pass(p.b.data.path());
    cycle(&[&p.a, &p.b]);
    p.blobs()
        .iter()
        .for_each(|b| std::fs::remove_file(b).unwrap());
    assert!(folder_files(&p.b.data.path().join(CACHE_FOLDER)).is_empty());
}

#[test]
fn every_short_run_of_events_settles_with_no_file_lost_or_left_behind() {
    let runs: Vec<[Step; 4]> = STEPS
        .iter()
        .flat_map(|a| STEPS.iter().map(move |b| (*a, *b)))
        .flat_map(|(a, b)| STEPS.iter().map(move |c| [Step::SenderSyncs, a, b, *c]))
        .filter(|steps| does_something(steps))
        .collect();
    assert!(runs.len() > 100, "{}", runs.len());
    let share = runs.len().div_ceil(8);
    std::thread::scope(|threads| {
        for runs in runs.chunks(share) {
            threads.spawn(move || {
                let p = pair();
                p.file("a.pdf", PDF);
                for steps in runs {
                    walk(&p, steps);
                    clear(&p);
                }
            });
        }
    });
}

#[test]
fn a_cached_copy_stays_while_any_place_still_points_at_it() {
    let data = tmp();
    let folder = data.path().join(CACHE_FOLDER).join("scope");
    let copy = folder.join(format!("{}.pdf", "a".repeat(26)));
    let url = Url::from_file_path(&copy).unwrap().to_string();
    let snapshot = |pinned: bool| {
        let other = "https://example.com/";
        let (now, home) = if pinned {
            (other, url.as_str())
        } else {
            (url.as_str(), other)
        };
        serde_json::json!({ "url": now, "pinnedUrl": home, "profileId": "default" })
    };
    for places in 0u32..32 {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&copy, PDF).unwrap();
        let store = fresh_store("places");
        let window = open_win(&store, &ProfileId::new("default"), None);
        let mut state: BrowserState = (*store.snapshot()).clone();
        let has = |place: u32| places & (1 << place) != 0;
        for (place, pinned) in [(0, false), (1, true)] {
            if has(place) {
                let id = TabId::new(format!("t{place}"));
                let mut tab =
                    Tab::new(id.clone(), window.clone(), ProfileId::new("default"), "", 1);
                if pinned {
                    tab.pinned_url = Some(url.clone());
                } else {
                    tab.url.clone_from(&url);
                }
                std::sync::Arc::make_mut(&mut state.tabs).insert(id, std::sync::Arc::new(tab));
            }
        }
        if has(2) || has(3) {
            let entry = serde_json::json!({ "id": "c", "closedAt": 1, "tab": snapshot(has(3)) });
            std::sync::Arc::make_mut(&mut state.closed)
                .tabs
                .push(serde_json::from_value(entry).unwrap());
        }
        if has(4) {
            let mut parked = snapshot(false);
            parked["id"] = "p".into();
            let mut pins = ardia_state::closed::ParkedPins::default();
            pins.tabs.push(serde_json::from_value(parked).unwrap());
            std::sync::Arc::make_mut(&mut state.persisted)
                .parked_pins
                .insert(ProfileId::new("default"), pins);
        }
        two_days_pass(data.path());
        super::local_files::remove_unused_copies(data.path(), &state);
        assert!(copy.exists(), "a day starts when it is first unused");
        two_days_pass(data.path());
        super::local_files::remove_unused_copies(data.path(), &state);
        assert_eq!(copy.exists(), places != 0, "{places:05b}");
    }
}

#[test]
fn a_copy_used_again_gets_a_new_day() {
    let p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a, &p.b]);
    let tab = copies(&p.b).remove(0);
    let copy = Url::parse(&tab.url).unwrap().to_file_path().unwrap();
    let show = |url: &str| {
        let mut state = (*p.b.store.snapshot()).clone();
        let mut moved = tab.clone();
        url.clone_into(&mut moved.url);
        std::sync::Arc::make_mut(&mut state.tabs)
            .insert(moved.id.clone(), std::sync::Arc::new(moved));
        p.b.store.replace(state);
    };
    for _ in 0..2 {
        show("https://example.com/next");
        cycle(&[&p.b]);
        show(&tab.url);
        two_days_pass(p.b.data.path());
        cycle(&[&p.b]);
        assert!(copy.exists());
    }
    show("https://example.com/next");
    cycle(&[&p.b]);
    assert!(copy.exists());
    two_days_pass(p.b.data.path());
    cycle(&[&p.b]);
    assert!(!copy.exists());
}

#[test]
fn a_close_that_got_no_answer_is_tried_again() {
    let p = pair();
    let tab = p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a, &p.b]);
    close(&p.a, tab);
    cycle(&[&p.a]);
    let unanswered = &p.b.engine.host().unanswered;
    unanswered.store(1, std::sync::atomic::Ordering::Release);
    cycle(&[&p.b]);
    assert_eq!(copies(&p.b).len(), 1);
    cycle(&[&p.b]);
    assert!(copies(&p.b).is_empty());
}

#[test]
fn a_close_that_got_no_answer_is_tried_again_after_the_profile_stops() {
    let p = pair();
    let tab = p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a, &p.b]);
    close(&p.a, tab);
    cycle(&[&p.a]);
    assert!(
        p.b.engine
            .set_profile_synced(&ProfileId::new("default"), false)
    );
    let unanswered = &p.b.engine.host().unanswered;
    unanswered.store(1, std::sync::atomic::Ordering::Release);
    cycle(&[&p.b]);
    assert_eq!(copies(&p.b).len(), 1);
    cycle(&[&p.b]);
    assert!(copies(&p.b).is_empty());
    let doc = p.b.engine.doc.lock();
    assert!(!doc.profiles["default"].extra.contains_key("retire"));
}

#[test]
fn a_copy_whose_receipt_was_lost_still_closes_with_its_file() {
    for used in [0, 1, -5000] {
        let p = pair();
        let tab = p.open(&p.file("a.pdf", PDF));
        cycle(&[&p.a, &p.b]);
        p.b.engine.doc.lock().extra.shift_remove("localFiles");
        if used != 0 {
            let mut state = (*p.b.store.snapshot()).clone();
            for tab in copies(&p.b) {
                let mut opened = tab.clone();
                opened.last_active_at += used;
                std::sync::Arc::make_mut(&mut state.tabs)
                    .insert(tab.id, std::sync::Arc::new(opened));
            }
            p.b.store.replace(state);
        }
        cycle(&[&p.b]);
        close(&p.a, tab);
        cycle(&[&p.a, &p.b]);
        assert_eq!(copies(&p.b).len(), usize::from(used != 0), "{used}");
    }
}

#[test]
fn a_folder_that_refuses_writes_costs_one_cycle_four_tries() {
    let p = pair();
    for n in 0..6 {
        p.open(&p.file(&format!("{n}.pdf"), PDF));
    }
    let device = p.a.dev_id();
    let cx = p.a.engine.context(&p.a.engine.inner.lock(), &device, None);
    let vault = p.sync_folder(&p.a);
    let files = p.a.engine.local_files(&vault);
    let mut round = super::adapters::local_files::Round::new(files);
    super::vault::FAIL_WRITES.with(|fails| fails.set(true));
    let profile = ProfileId::new("default");
    super::adapters::local_files::send(&cx, &profile, &scope(&p.a), &mut round, true);
    super::vault::FAIL_WRITES.with(|fails| fails.set(false));
    super::adapters::local_files::send(&cx, &profile, &scope(&p.a), &mut round, true);
    assert!(
        p.blobs().is_empty(),
        "the four tries of this cycle are used up"
    );
    cycle(&[&p.a]);
    assert_eq!(p.blobs().len(), 4);
}

fn receive_around(p: &Pair, between: impl FnOnce()) {
    let (device, scope, vault) = (p.b.dev_id(), scope(&p.b), p.sync_folder(&p.b));
    let inner = p.b.engine.inner.lock();
    let cx = p.b.engine.context(&inner, &device, None);
    let mut round = super::adapters::local_files::Round::new(p.b.engine.local_files(&vault));
    let mut receive = || {
        let synced = inner.scopes.get(&scope);
        let profile = ProfileId::new("default");
        super::adapters::local_files::receive(&cx, &profile, &scope, &mut round, synced, true);
    };
    receive();
    between();
    receive();
}

#[test]
fn a_full_disk_costs_one_cycle_four_tries() {
    let p = pair();
    for n in 0..6 {
        p.open(&p.file(&format!("{n}.pdf"), PDF));
    }
    cycle(&[&p.a, &p.a]);
    assert_eq!(p.blobs().len(), 6);
    let blocked = p.b.data.path().join(CACHE_FOLDER);
    std::fs::write(&blocked, "in the way").unwrap();
    cycle(&[&p.b]);
    receive_around(&p, || std::fs::remove_file(&blocked).unwrap());
    assert!(
        copies(&p.b).is_empty(),
        "the four tries of this cycle are used up"
    );
    cycle(&[&p.b]);
    assert_eq!(copies(&p.b).len(), 4);
    cycle(&[&p.b]);
    assert_eq!(copies(&p.b).len(), 6, "every file is tried again");
}

#[test]
fn files_read_before_they_are_whole_cost_four_tries_and_hold_no_other_file_back() {
    let p = pair();
    for n in 0..6 {
        p.open(&p.file(&format!("{n}.pdf"), PDF));
    }
    cycle(&[&p.a, &p.a]);
    let blobs = p.blobs();
    assert_eq!(blobs.len(), 6);
    let whole: Vec<Vec<u8>> = blobs.iter().map(|b| std::fs::read(b).unwrap()).collect();
    for (path, bytes) in blobs.iter().zip(&whole).take(5) {
        let mut half = bytes.clone();
        half[700..].fill(0);
        std::fs::write(path, half).unwrap();
    }
    cycle(&[&p.b, &p.b]);
    assert_eq!(copies(&p.b).len(), 1, "the whole one gets its turn");
    receive_around(&p, || {
        for (path, bytes) in blobs.iter().zip(&whole) {
            std::fs::write(path, bytes).unwrap();
        }
    });
    assert_eq!(copies(&p.b).len(), 1, "the four tries are used up");
    cycle(&[&p.b]);
    assert_eq!(copies(&p.b).len(), 5);
    cycle(&[&p.b]);
    assert_eq!(copies(&p.b).len(), 6);
}

#[test]
fn a_copy_without_a_receipt_closes_when_its_file_is_already_gone() {
    for opened in [false, true] {
        let p = pair();
        let sent = p.open(&p.file("a.pdf", PDF));
        cycle(&[&p.a, &p.b]);
        p.b.engine.doc.lock().extra.shift_remove("localFiles");
        if opened {
            let mut state = (*p.b.store.snapshot()).clone();
            let mut tab = copies(&p.b).remove(0);
            tab.last_active_at += 1;
            std::sync::Arc::make_mut(&mut state.tabs)
                .insert(tab.id.clone(), std::sync::Arc::new(tab));
            p.b.store.replace(state);
        }
        close(&p.a, sent);
        cycle(&[&p.a, &p.b]);
        assert_eq!(copies(&p.b).len(), usize::from(opened), "opened: {opened}");
    }
}

fn pin(mac: &Mac, tab: TabId, pin: Option<TabPin>) {
    mac.store.dispatch(Action::SetPin { tab, pin }).unwrap();
}

fn showing(mac: &Mac, address: &Url) -> Vec<Tab> {
    let state = mac.store.snapshot();
    let tabs = state.tabs.values().filter(|t| t.url == address.as_str());
    tabs.map(|tab| (**tab).clone()).collect()
}

fn plant_a_tab_by_undoing_a_pin(p: &Pair) -> Url {
    let secret = Url::from_file_path(p.file("Documents/secret.pdf", PDF)).unwrap();
    let pin_all = |as_tile: bool| {
        let state = p.a.store.snapshot();
        for tab in state.tabs.keys().cloned() {
            if p.a.store.snapshot().tabs.contains_key(&tab) {
                pin(&p.a, tab, as_tile.then_some(TabPin::TILE));
            }
        }
    };
    add_tab(&p.a, secret.as_str());
    pin_all(true);
    cycle(&[&p.a, &p.b]);
    assert!(showing(&p.b, &secret)[0].pin.is_some());
    pin_all(false);
    cycle(&[&p.a, &p.b]);
    let left = showing(&p.b, &secret).remove(0);
    assert!(left.pin.is_none(), "the pin became a regular tab");
    assert!(!left.page.has_page(), "nobody opened it");
    secret
}

#[test]
fn a_tab_another_device_made_is_never_sent_until_the_person_opens_its_file() {
    let p = pair();
    let secret = plant_a_tab_by_undoing_a_pin(&p);
    cycle(&[&p.b, &p.b]);
    assert!(sent_addresses(&p.b).is_empty() && p.blobs().is_empty());
    open_here(&p.b, secret.as_str());
    cycle(&[&p.b]);
    assert_eq!(sent_addresses(&p.b), [secret.as_str()]);
    assert_eq!(p.blobs().len(), 1);
}

#[test]
fn a_file_tab_from_before_this_version_is_never_sent() {
    let mut p = pair();
    let secret = plant_a_tab_by_undoing_a_pin(&p);
    let session = (*p.b.store.snapshot()).clone();
    let _data = crash_and_restart(&mut p, session);
    assert_eq!(showing(&p.b, &secret).len(), 1);
    cycle(&[&p.b, &p.b]);
    assert!(sent_addresses(&p.b).is_empty() && p.blobs().is_empty());
    p.b.store.abandon_unsaved(Duration::from_secs(20));
}

#[test]
fn a_file_pinned_in_another_profile_is_never_sent() {
    let p = pair();
    let (work, there) = second_profile(&p);
    let secret = Url::from_file_path(p.file("Documents/secret.pdf", PDF)).unwrap();
    open_win(&p.a.store, &work, Some(secret.as_str()));
    let planted = showing(&p.a, &secret).remove(0).id;
    pin(&p.a, planted.clone(), Some(TabPin::TILE));
    cycle(&[&p.a, &p.b]);
    let pinned = showing(&p.b, &secret).remove(0);
    assert!(pinned.pin.is_some() && pinned.profile_id == there);
    add_tab(&p.b, secret.as_str());
    cycle(&[&p.b, &p.b]);
    assert!(sent_addresses(&p.b).is_empty());
    pin(&p.a, planted, None);
    cycle(&[&p.a, &p.b, &p.b]);
    assert!(!showing(&p.b, &secret).is_empty());
    assert!(sent_addresses(&p.b).is_empty() && p.blobs().is_empty());
}

#[test]
fn a_quit_never_waits_for_a_local_file_in_the_sync_folder() {
    use std::sync::atomic::Ordering;
    let p = pair();
    p.open(&p.file("a.pdf", PDF));
    let engine = &p.a.engine;
    engine.folder_patience.wait_at_quit(Duration::ZERO);
    let vault = p.sync_folder(&p.a);
    let files = engine.local_files(&vault);
    let file = Url::from_file_path(p.home.path().join("a.pdf")).unwrap();
    let scope = scope(&p.a);
    engine.quitting.store(true, Ordering::Release);
    assert!(files.send(&scope, file.as_str()).is_err());
    assert!(p.blobs().is_empty());
    engine.quitting.store(false, Ordering::Release);
    let record = files.send(&scope, file.as_str()).unwrap();
    assert_eq!(p.blobs().len(), 1);
    engine.quitting.store(true, Ordering::Release);
    assert!(matches!(
        files.receive(&scope, &record),
        super::local_files::Received::Waiting
    ));
    assert!(vault.blob_ids(&scope).is_none());
    assert!(vault.remove_blobs(&scope, &[record.blob]).is_err());
    assert_eq!(p.blobs().len(), 1);
    engine.quitting.store(false, Ordering::Release);
}

#[test]
fn files_that_couldnt_be_written_wait_behind_one_without_a_turn() {
    let p = pair();
    let mut addresses: Vec<String> = Vec::new();
    for n in 0..6 {
        let file = p.file(&format!("{n}.pdf"), PDF);
        p.open(&file);
        addresses.push(Url::from_file_path(file).unwrap().into());
    }
    let (device, vault) = (p.a.dev_id(), p.sync_folder(&p.a));
    let send = |writes_fail: bool| {
        let inner = p.a.engine.inner.lock();
        let cx = p.a.engine.context(&inner, &device, None);
        let mut round = super::adapters::local_files::Round::new(p.a.engine.local_files(&vault));
        let (profile, scope) = (ProfileId::new("default"), scope(&p.a));
        super::vault::FAIL_WRITES.with(|fails| fails.set(writes_fail));
        super::adapters::local_files::send(&cx, &profile, &scope, &mut round, true);
        super::vault::FAIL_WRITES.with(|fails| fails.set(false));
    };
    send(true);
    assert!(sent_addresses(&p.a).is_empty());
    send(false);
    let sent = sent_addresses(&p.a);
    assert_eq!(sent.len(), 4);
    assert!(sent.contains(&addresses[4]) && sent.contains(&addresses[5]));
    send(false);
    assert_eq!(sent_addresses(&p.a).len(), 6);
}

#[test]
fn a_reopened_or_duplicated_copy_stays_when_the_sender_closes_its_file() {
    for duplicated in [false, true] {
        let p = pair();
        let sent = p.open(&p.file("a.pdf", PDF));
        cycle(&[&p.a, &p.b]);
        let delivered = copies(&p.b).remove(0);
        let open_again = if duplicated {
            Action::DuplicateTab {
                tab: delivered.id.clone(),
                background: false,
            }
        } else {
            close(&p.b, delivered.id.clone());
            Action::ReopenClosed { window: None }
        };
        p.b.store.dispatch(open_again).unwrap();
        let mut others = copies(&p.b);
        others.retain(|tab| tab.id != delivered.id);
        let opened = others.remove(0);
        assert_eq!(
            opened.last_active_at, opened.created_at,
            "it is made and selected at once"
        );
        let state = p.b.store.snapshot();
        let beside = state.windows[&opened.window_id]
            .tab_ids
            .iter()
            .find(|id| cached_blob(&state.tabs[*id].url).is_none())
            .unwrap();
        for action in [
            Action::ActivateTab {
                tab: beside.clone(),
            },
            Action::SleepTabs {
                tabs: vec![opened.id.clone()],
            },
        ] {
            p.b.store.dispatch(action).unwrap();
        }
        let asleep = p.b.store.snapshot().tabs[&opened.id].page.kind.clone();
        assert_eq!(asleep, PageKind::Asleep);
        close(&p.a, sent);
        cycle(&[&p.a, &p.b]);
        let left: Vec<TabId> = copies(&p.b).into_iter().map(|tab| tab.id).collect();
        assert_eq!(left, [opened.id], "duplicated: {duplicated}");
    }
}

#[test]
fn a_dismissed_copy_stays_away_after_a_restart() {
    let mut p = pair();
    p.open(&p.file("a.pdf", PDF));
    cycle(&[&p.a, &p.b]);
    close(&p.b, copies(&p.b)[0].id.clone());
    p.b.store
        .dispatch(Action::ClearRecentlyClosed { window: None })
        .unwrap();
    cycle(&[&p.b]);
    p.b.engine.shutdown();
    p.b.engine = open_engine(p.b.data.path(), p.b.store.clone(), &p.b.name);
    p.b.engine.hooks.lock().home = Some(p.home.path().to_path_buf());
    cycle(&[&p.b, &p.b]);
    assert!(copies(&p.b).is_empty());
}
