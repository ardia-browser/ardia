use std::path::Path;
use std::sync::Arc;

use mobile_sync::companion::View;
use mobile_sync::{
    ChainStatus, CycleOutcome, EngineOptions, FsFolder, LocalBrowsing, LocalStore, LocalTabRecord,
    LocalVisitRecord, MemoryStore, SyncEngine as PhoneEngine, SyncFolder,
};
use state::actions::Action;
use state::history::{History, HistoryEntry};
use state::windows::WindowKind;
use state::{ProfileId, TabId};

use super::growth_invariants::{Node, bookmark_tree, enable_all_types, install_fake, node};

const PHONE: &str = "iphoneaaaaaaaaaaaaaaaaaaaa";
const OTHER_PHONE: &str = "iphonebbbbbbbbbbbbbbbbbbbb";
const MAC_TAB: &str = "https://mac-tab.example/";
const MAC_SENT: &str = "https://mac-sent.example/";
const MAC_HISTORY: &str = "https://mac-history.example/";
const MAC_BOOKMARK: &str = "https://mac-bookmark.example/";
const MAC_LOGIN: (&str, &str, &str) = ("https://mac-login.example", "ann", "mac secret");
const PHONE_TAB: &str = "https://phone-tab.example/";
const PHONE_SENT: &str = "https://phone-sent.example/";
const PHONE_HISTORY: &str = "https://phone-history.example/";
const PHONE_BOOKMARK: &str = "https://phone-bookmark.example/";
const PHONE_LOGIN: (&str, &str, &str) = ("https://phone-login.example", "bea", "phone secret");

fn open_tab(mac: &Node, url: &str) -> TabId {
    let window = mac
        .store
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(ProfileId::default_profile()),
            url: Some(url.to_owned()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap();
    mac.store.snapshot().windows[&window].tab_ids[0].clone()
}

fn seed_mac(mac: &Node) {
    let now = state::store::now_ms();
    let mut next = (*mac.store.snapshot()).clone();
    let engine = next.engine_profile(&ProfileId::default_profile());
    let entry = HistoryEntry {
        url: MAC_HISTORY.into(),
        title: "Mac history".into(),
        favicon: None,
        visits: 2,
        last_visit: now - 1_000,
        visit_times: vec![now - 5_000, now - 1_000],
        earlier_visit: None,
    };
    Arc::make_mut(&mut next.history)
        .insert(engine.clone(), Arc::new(History::from_entries(vec![entry])));
    let tree = bookmark_tree(vec![(
        "0000000a-1111-4111-8111-00000000000a",
        "bar@default",
        Some(MAC_BOOKMARK),
        "Mac bookmark",
    )]);
    Arc::make_mut(&mut next.bookmarks).insert(engine, Arc::new(tree));
    mac.store.replace(next);
    let (origin, user, password) = MAC_LOGIN;
    mac.data
        .lock()
        .logins
        .push((origin.into(), user.into(), password.into()));
}

fn mac_cycles(mac: &Node, n: usize) {
    for _ in 0..n {
        install_fake(&mac.engine, mac.fake.clone());
        mac.engine.run_cycle_now(false, true);
    }
}

fn phone_browsing() -> LocalBrowsing {
    let now = state::store::now_ms();
    LocalBrowsing {
        device_name: "Bea's iPhone".into(),
        tabs: Some(vec![LocalTabRecord {
            url: PHONE_TAB.into(),
            title: "Phone tab".into(),
            last_active_ms: now - 2_000,
            profile_sync_id: None,
        }]),
        visits: Some(vec![LocalVisitRecord {
            url: PHONE_HISTORY.into(),
            title: "Phone history".into(),
            visited_at_ms: vec![now - 9_000, now - 3_000],
            profile_sync_id: None,
        }]),
        fetched_due: Vec::new(),
    }
}

struct Phone {
    engine: PhoneEngine,
    entropy: Vec<u8>,
}

impl Phone {
    fn pair(mac: &Node, folder: &Path, device: &str) -> Phone {
        let words = mac.engine.recovery_words().unwrap().join(" ");
        let entropy = mobile_sync::keys::entropy_of(&words).unwrap();
        let store: Arc<dyn LocalStore> = Arc::new(MemoryStore::new());
        PhoneEngine::prepare_fresh(store.as_ref(), device, &[]).unwrap();
        let folder: Arc<dyn SyncFolder> = Arc::new(FsFolder::new(folder));
        let engine = PhoneEngine::new(
            device,
            entropy.as_slice(),
            folder,
            "file:///sync/",
            store,
            EngineOptions::default(),
        )
        .unwrap();
        Phone {
            engine,
            entropy: entropy.to_vec(),
        }
    }

    fn cycle(&mut self) -> CycleOutcome {
        let outcome = self.engine.cycle(&phone_browsing(), false, None).unwrap();
        assert_eq!(outcome.status, ChainStatus::Ok);
        outcome
    }

    fn view(&mut self) -> View {
        self.engine.forget_view();
        self.cycle().snapshot.unwrap().view
    }
}

fn paired_mac() -> (tempfile::TempDir, Node) {
    let folder = tempfile::tempdir().unwrap();
    let mac = node("Ann's MacBook Pro");
    enable_all_types(&mac.engine);
    seed_mac(&mac);
    open_tab(&mac, MAC_TAB);
    mac.engine
        .turn_on(&folder.path().to_string_lossy())
        .unwrap();
    mac_cycles(&mac, 2);
    (folder, mac)
}

fn sync_id_of(mac: &Node) -> String {
    mac.engine.doc.lock().profiles["default"].sync_id.clone()
}

#[test]
fn the_phone_reads_what_the_macs_rust_sync_wrote() {
    let (folder, mac) = paired_mac();
    let mut phone = Phone::pair(&mac, folder.path(), PHONE);
    phone.cycle();
    mac_cycles(&mac, 1);
    let sent = open_tab(&mac, MAC_SENT);
    assert!(
        mac.engine.send_tab(&sent, PHONE),
        "the Mac offers the phone as a send target"
    );
    mac_cycles(&mac, 1);
    let outcome = phone.cycle();
    assert!(
        outcome
            .received
            .iter()
            .any(|r| r.url == MAC_SENT
                && r.from_device_id == mac.engine.published().device_id.unwrap()),
        "send: {:?}",
        outcome.received
    );
    let view = phone.view();
    let me = mac.engine.published().device_id.unwrap();
    let device = view
        .devices
        .iter()
        .find(|d| d.id == me)
        .expect("dev: from the Mac");
    assert_eq!(device.name, "Ann's MacBook Pro");
    assert!(device.can_receive_tabs);
    let profile = view
        .profiles
        .iter()
        .find(|p| p.sync_id == sync_id_of(&mac))
        .expect("prof: from the Mac");
    assert!(
        profile
            .device_tabs
            .iter()
            .any(|d| d.device_id == me && d.tabs.iter().any(|t| t.url == MAC_TAB)),
        "tabs: {:?}",
        profile.device_tabs
    );
    assert!(
        profile
            .history
            .iter()
            .any(|h| h.url == MAC_HISTORY && h.visits >= 2.0),
        "h: {:?}",
        profile.history
    );
    let mut stack = profile.bookmarks.clone();
    let mut found = false;
    while let Some(b) = stack.pop() {
        found |= b.url.as_deref() == Some(MAC_BOOKMARK);
        stack.extend(b.children.unwrap_or_default());
    }
    assert!(found, "bm: {:?}", profile.bookmarks);
    let (origin, user, password) = MAC_LOGIN;
    let login = view
        .logins
        .iter()
        .find(|o| o.owner == profile.logins_owner)
        .and_then(|o| {
            o.logins
                .iter()
                .find(|l| l.origin == origin && l.username == user)
        })
        .expect("pws: from the Mac");
    assert_eq!(
        phone
            .engine
            .open_password(&login.sealed, origin, user, &phone.entropy)
            .unwrap()
            .as_str(),
        password
    );
}

#[test]
fn the_macs_rust_sync_applies_what_the_phone_wrote() {
    let (folder, mac) = paired_mac();
    let mut phone = Phone::pair(&mac, folder.path(), OTHER_PHONE);
    phone.cycle();
    mac_cycles(&mac, 1);
    let view = phone.view();
    let me = mac.engine.published().device_id.unwrap();
    let profile = view
        .profiles
        .iter()
        .find(|p| p.sync_id == sync_id_of(&mac))
        .unwrap()
        .clone();
    phone
        .engine
        .send(
            PHONE_SENT,
            "Phone sent",
            &me,
            &profile.sync_id,
            "phonesendaaaaaaaaaaaaaaaaa",
            None,
        )
        .unwrap();
    assert!(
        phone
            .engine
            .add_bookmark(PHONE_BOOKMARK, "Phone bookmark", &profile.sync_id)
            .unwrap()
    );
    let (origin, user, password) = PHONE_LOGIN;
    let sealed = phone
        .engine
        .seal_password(password, origin, user, &phone.entropy)
        .unwrap();
    phone
        .engine
        .save_login(
            &profile.logins_owner,
            origin,
            user,
            &sealed,
            &profile.sync_id,
        )
        .unwrap();
    phone.cycle();
    phone.cycle();
    mac_cycles(&mac, 3);

    let published = mac.engine.published();
    assert!(
        published.view.devices.iter().any(|d| d.id == OTHER_PHONE),
        "dev: {:?}",
        published.view.devices
    );
    let remote = &published.view.remote_tabs[&ProfileId::default_profile()];
    assert!(
        remote
            .iter()
            .any(|d| d.device_id == OTHER_PHONE && d.tabs.iter().any(|t| t.url == PHONE_TAB)),
        "tabs: {remote:?}"
    );
    let state = mac.store.snapshot();
    assert!(
        state.tabs.values().any(|t| t.url == PHONE_SENT),
        "send: the Mac opened the sent tab"
    );
    let calls = mac.fake.calls.lock().clone();
    assert!(
        calls.iter().any(
            |(name, args)| name == "ac_history_add" && args.to_string().contains(PHONE_HISTORY)
        ),
        "h: {:?}",
        calls.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    let engine = state.engine_profile(&ProfileId::default_profile());
    assert!(
        state.bookmarks[&engine].find_url(PHONE_BOOKMARK).is_some(),
        "bm: the Mac applied the phone's bookmark"
    );
    let logins = mac.data.lock().logins.clone();
    assert!(
        logins
            .iter()
            .any(|(o, u, p)| o == origin && u == user && p == password),
        "pws: {:?}",
        logins.iter().map(|(o, u, _)| (o, u)).collect::<Vec<_>>()
    );
}

mod folded_folders {
    use std::sync::Arc;

    use serde_json::{Value, json};
    use state::actions::{Action, ProfilePatch};
    use state::groups::MAX_GROUP_DEPTH;
    use state::store::{SteppedClock, now_ms};
    use state::sync_engine::apply_batches::UNSEEN_KEPT_MS;
    use state::sync_engine::scope::{LogFile, Op, log_payload};
    use state::sync_engine::sync_core::{SyncKeys, phrase};
    use state::sync_engine::{Transport, format_hlc};
    use state::{GroupId, WindowId};
    use tempfile::TempDir;

    use crate::adapters::pinned::open_tabs::closed_open_tabs;
    use crate::profile_scope;
    use crate::rebase_tests::default_profile;
    use crate::tests::{Mac, mac, open_engine, open_win, tmp};
    use crate::vault::{PlainFolders, Vault};

    const LEVELS: usize = 40;
    const ANCHOR: usize = MAX_GROUP_DEPTH - 3;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Tree {
        Pinned,
        OpenTabs,
    }

    const TREES: [Tree; 2] = [Tree::Pinned, Tree::OpenTabs];

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Step {
        Cycle,
        Quit,
        Upgrade,
        MoveSecondLevelToTop,
        MoveSecondLevelBack,
        MoveTreeDeeper,
        MoveTreeBack,
        ReopenWindow,
        DeleteDeepestShown,
    }

    const STEPS: [Step; 8] = [
        Step::Quit,
        Step::Upgrade,
        Step::MoveSecondLevelToTop,
        Step::MoveSecondLevelBack,
        Step::MoveTreeDeeper,
        Step::MoveTreeBack,
        Step::ReopenWindow,
        Step::DeleteDeepestShown,
    ];

    impl Tree {
        fn folder(self, level: usize) -> String {
            match self {
                Tree::Pinned if level == 0 => "pin:g:G0".to_owned(),
                Tree::Pinned => format!("pinn:g:G{level}"),
                Tree::OpenTabs => format!("otab:g:G{level}"),
            }
        }

        fn deep_page(self) -> &'static str {
            match self {
                Tree::Pinned => "pinn:t:k1",
                Tree::OpenTabs => "otab:t:deep",
            }
        }

        fn phone_ops(self) -> Vec<(String, Value)> {
            let now = now_ms();
            let deepest = format!("G{}", LEVELS - 1);
            let folder = |name: &str, parent: Option<String>| match (self, &parent) {
                (Tree::Pinned, None) => json!({"n": name, "i": null, "c": null, "pos": "l"}),
                _ => json!({"n": name, "i": null, "c": null, "p": parent}),
            };
            let mut ops: Vec<(String, Value)> = (0..LEVELS)
                .map(|level| {
                    let parent = level.checked_sub(1).map(|p| format!("G{p}"));
                    (
                        self.folder(level),
                        folder(&format!("Level {level}"), parent),
                    )
                })
                .collect();
            match self {
                Tree::Pinned => {
                    for (key, group, url, pos) in [
                        ("k1", "G0", "https://deep.example/", "l"),
                        ("k2", "Other", "https://other.example/", "m"),
                        ("k3", "G0", "https://anchor.example/", "n"),
                    ] {
                        let pin = json!({
                            "g": group, "u": url, "t": null, "i": null, "ti": "", "pos": pos,
                        });
                        ops.push((format!("pin:t:{key}"), pin));
                    }
                    ops.push(("pin:g:Other".to_owned(), folder("Other", None)));
                    ops.push(("pinn:t:k1".to_owned(), json!({"g": deepest})));
                    ops.push(("pinn:t:k3".to_owned(), json!({"g": format!("G{ANCHOR}")})));
                }
                Tree::OpenTabs => {
                    ops.push(("otab:on".to_owned(), json!({"on": true})));
                    ops.push(("otab:g:Other".to_owned(), folder("Other", None)));
                    let anchor = format!("G{ANCHOR}");
                    for (key, group, url, pos) in [
                        ("deep", deepest.as_str(), "https://deep.example/", "l"),
                        ("other", "Other", "https://other.example/", "m"),
                        ("anchor", anchor.as_str(), "https://anchor.example/", "n"),
                    ] {
                        let tab = json!({
                            "u": url, "t": "", "pos": pos, "g": group, "a": now - 60_000,
                        });
                        ops.push((format!("otab:t:{key}"), tab));
                    }
                }
            }
            ops
        }
    }

    struct Synced {
        mac: Mac,
        _clock: SteppedClock,
        _folder: TempDir,
        tree: Tree,
        moved: bool,
        sent_a_move: bool,
        deleted_from: usize,
    }

    fn phone_writes(m: &Mac, folder: &TempDir, ops: Vec<(String, Value)>) {
        phone_writes_file(m, folder, 1, ops);
    }

    fn phone_writes_file(m: &Mac, folder: &TempDir, seq: u64, ops: Vec<(String, Value)>) {
        let entropy = phrase::entropy(&m.words()).unwrap();
        let keys = Arc::new(SyncKeys::new(&*entropy));
        let vault = Vault::new(folder.path(), keys, Arc::new(PlainFolders));
        let at = now_ms();
        let ops = ops
            .into_iter()
            .enumerate()
            .map(|(i, (k, v))| Op {
                k,
                h: format_hlc(at, i as u64, "phone"),
                v,
            })
            .collect();
        let file = LogFile {
            v: 1,
            kind: "log".into(),
            device: "phone".into(),
            seq,
            at,
            ops,
        };
        let sync_id = m.engine.doc.lock().profiles["default"].sync_id.clone();
        vault
            .write(&profile_scope(&sync_id), &log_payload(&file))
            .unwrap();
    }

    fn a_mac_that_just_synced_a_phones_deep_tree(tree: Tree) -> Synced {
        a_mac_that_just_synced(tree, tree.phone_ops())
    }

    fn phone_moves_level_one_to_top(tree: Tree, ops: &[(String, Value)]) -> Vec<(String, Value)> {
        match tree {
            Tree::Pinned => {
                let top = json!({"n": "Level 1", "i": null, "c": null, "pos": "m"});
                let mut moved = vec![
                    ("pinn:g:G1".to_owned(), Value::Null),
                    ("pin:g:G1".to_owned(), top),
                ];
                for (key, mut pin) in ops.iter().cloned() {
                    if key.starts_with("pin:t:") && pin["g"] == json!("G0") {
                        pin["g"] = json!("G1");
                        moved.push((key, pin));
                    }
                }
                moved
            }
            Tree::OpenTabs => {
                let top = json!({"n": "Level 1", "i": null, "c": null, "p": null});
                vec![("otab:g:G1".to_owned(), top)]
            }
        }
    }

    fn a_mac_that_just_synced(tree: Tree, ops: Vec<(String, Value)>) -> Synced {
        let clock = SteppedClock::from(now_ms());
        let (folder, mac) = (tmp(), mac("pc-a"));
        let profile = default_profile();
        open_win(&mac.store, &profile, Some("https://start.example/"));
        let patch = ProfilePatch {
            sync_tabs: Some(true),
            ..ProfilePatch::default()
        };
        let turn_on = Action::UpdateProfile { profile, patch };
        mac.store.dispatch(turn_on).unwrap();
        assert!(mac.engine.set_type_synced("pinned", true));
        assert!(mac.engine.set_type_synced("tabs", true));
        mac.turn_on_dir(folder.path());
        phone_writes(&mac, &folder, ops);
        mac.cycles(1);
        let synced = Synced {
            mac,
            _folder: folder,
            _clock: clock,
            tree,
            moved: false,
            sent_a_move: false,
            deleted_from: LEVELS,
        };
        assert!(synced.local(MAX_GROUP_DEPTH).is_some(), "{tree:?}");
        assert!(synced.local(MAX_GROUP_DEPTH + 1).is_none(), "{tree:?}");
        synced
    }

    impl Synced {
        fn group(&self, key: &str) -> Option<GroupId> {
            let pinned = self.tree == Tree::Pinned;
            let s = self.mac.store.snapshot();
            let mut groups = s.groups.values();
            groups
                .find(|g| g.pin_key() == key && g.pinned == pinned)
                .map(|g| g.id.clone())
        }

        fn local(&self, level: usize) -> Option<GroupId> {
            self.group(&format!("G{level}"))
        }

        fn record(&self, key: &str) -> Value {
            let sync_id = self.mac.engine.doc.lock().profiles["default"]
                .sync_id
                .clone();
            let inner = self.mac.engine.inner.lock();
            let records = &inner.scopes[&profile_scope(&sync_id)].records;
            records.get(key).map_or(Value::Null, |r| r.v.clone())
        }

        fn deleted(&self, levels: std::ops::Range<usize>) -> Vec<usize> {
            levels
                .filter(|level| self.record(&self.tree.folder(*level)).is_null())
                .collect()
        }

        fn edit(&self, action: Action) -> bool {
            let before = self.mac.store.snapshot();
            if self.mac.store.dispatch(action).is_err() {
                return false;
            }
            let after = self.mac.store.snapshot();
            self.mac.engine.note_pin_choices(&before, &after);
            let closes = closed_open_tabs(&before, &after, false);
            self.mac.engine.record_open_tab_closes(&closes);
            true
        }

        fn move_folder(&mut self, folder: &str, into: Option<&str>) {
            let parent = into.map(|key| self.group(key));
            let (Some(group), false) = (self.group(folder), parent == Some(None)) else {
                return;
            };
            let action = Action::MoveGroup {
                group,
                before: None,
                pinned: self.tree == Tree::Pinned,
                parent: parent.flatten(),
            };
            self.moved |= self.edit(action);
        }

        fn windows(&self) -> Vec<WindowId> {
            self.mac.store.snapshot().windows.keys().cloned().collect()
        }

        fn quit_and_reopen(&mut self) {
            assert!(self.mac.engine.shutdown());
            let data = self.mac.data.path().to_path_buf();
            self.mac.engine = open_engine(&data, self.mac.store.clone(), &self.mac.name);
        }

        fn forget_folds_like_an_earlier_build(&mut self) {
            let sync_id = self.mac.engine.doc.lock().profiles["default"]
                .sync_id
                .clone();
            {
                let mut inner = self.mac.engine.inner.lock();
                let state = inner.scopes.get_mut(&profile_scope(&sync_id)).unwrap();
                state.other.shift_remove("foldedGroups");
            }
            let mut next = (*self.mac.store.snapshot()).clone();
            Arc::make_mut(&mut next.persisted)
                .extra
                .shift_remove("foldedGroups");
            self.mac.store.replace(next);
            self.mac.engine.save();
            self.quit_and_reopen();
        }

        fn quit_while_applying(&mut self, ops: Vec<(String, Value)>) {
            phone_writes_file(&self.mac, &self._folder, 2, ops);
            self.mac.engine.hooks.lock().launch = Some("before the quit".to_owned());
            self.mac.engine.inner.lock().scope_out = Some(Box::new(|scope| {
                if scope != crate::APP_SCOPE {
                    std::panic::resume_unwind(Box::new("quit before this cycle was saved"));
                }
            }));
            self.mac.cycles(1);
            self.quit_and_reopen();
            self.mac.engine.hooks.lock().launch = Some("after the quit".to_owned());
        }

        fn cycle(&mut self) {
            self.mac.cycles(1);
            self.sent_a_move |= self.moved;
        }

        fn run(&mut self, step: Step) {
            match step {
                Step::Cycle => self.cycle(),
                Step::Quit => self.quit_and_reopen(),
                Step::Upgrade if !self.sent_a_move => self.forget_folds_like_an_earlier_build(),
                Step::Upgrade => {}
                Step::MoveSecondLevelToTop => self.move_folder("G1", None),
                Step::MoveSecondLevelBack => self.move_folder("G1", Some("G0")),
                Step::MoveTreeDeeper | Step::MoveTreeBack => {
                    let root = if self.local(0).is_some() { "G0" } else { "G1" };
                    let parent = matches!(step, Step::MoveTreeDeeper).then_some("Other");
                    self.move_folder(root, parent);
                }
                Step::ReopenWindow if self.tree == Tree::Pinned => {
                    for window in self.windows() {
                        assert!(self.edit(Action::CloseWindow { window }));
                    }
                    self.cycle();
                    open_win(&self.mac.store, &default_profile(), None);
                }
                Step::ReopenWindow => {}
                Step::DeleteDeepestShown if self.deleted_from == LEVELS => {
                    let shown = (0..LEVELS).rev().find_map(|l| Some((l, self.local(l)?)));
                    if let Some((level, group)) = shown {
                        assert!(self.edit(Action::DeleteGroup { group }));
                        self.deleted_from = level;
                    }
                }
                Step::DeleteDeepestShown => {}
            }
        }

        fn check(&self, case: &str) {
            let gone = self.deleted_from..LEVELS;
            let hidden_left: Vec<usize> = gone
                .clone()
                .filter(|level| !self.record(&self.tree.folder(*level)).is_null())
                .collect();
            assert!(
                hidden_left.is_empty(),
                "{case}: {hidden_left:?} outlived their folder"
            );
            let emptied =
                |level: usize| !gone.is_empty() && level > ANCHOR && self.local(level).is_none();
            let mut lost = self.deleted(2..self.deleted_from);
            lost.retain(|level| !emptied(*level));
            assert!(
                lost.is_empty(),
                "{case}: {lost:?} were published as deleted"
            );
            if gone.is_empty() {
                assert_eq!(
                    self.record(self.tree.deep_page())["g"],
                    json!(format!("G{}", LEVELS - 1)),
                    "{case}: the deepest page stays in its folder"
                );
            }
        }
    }

    #[test]
    fn a_quit_right_after_syncing_keeps_the_folded_folders_when_a_parent_moves() {
        for tree in TREES {
            let mut synced = a_mac_that_just_synced_a_phones_deep_tree(tree);
            for step in [Step::Quit, Step::Cycle, Step::Cycle] {
                synced.run(step);
            }
            synced.run(Step::MoveSecondLevelToTop);
            synced.mac.cycles(3);
            synced.check(&format!("{tree:?}"));
        }
    }

    #[test]
    fn folds_an_earlier_build_never_saved_survive_a_parent_moving() {
        for tree in TREES {
            let mut synced = a_mac_that_just_synced_a_phones_deep_tree(tree);
            synced.mac.cycles(1);
            synced.run(Step::Upgrade);
            synced.run(Step::MoveSecondLevelToTop);
            synced.mac.cycles(3);
            synced.check(&format!("{tree:?}"));
        }
    }

    #[test]
    fn a_missing_or_looping_parent_above_the_tree_keeps_the_folders_where_they_were_folded() {
        for tree in TREES {
            for above in ["Gone", "Ring"] {
                let mut ops = tree.phone_ops();
                let top = json!({"n": "Level 0", "i": null, "c": null, "p": above});
                let nested_top = match tree {
                    Tree::Pinned => "pinn:g:G0",
                    Tree::OpenTabs => "otab:g:G0",
                };
                ops.retain(|(key, _)| key != nested_top);
                ops.push((nested_top.to_owned(), top));
                if above == "Ring" {
                    let ring = json!({"n": "Ring", "i": null, "c": null, "p": "G0"});
                    ops.push((nested_top.replace("G0", "Ring"), ring));
                }
                let mut synced = a_mac_that_just_synced(tree, ops);
                let case = format!("{tree:?} under {above}");
                synced.run(Step::Quit);
                synced.mac.cycles(2);
                synced.check(&case);
                synced.run(Step::MoveSecondLevelToTop);
                synced.mac.cycles(3);
                synced.check(&format!("{case}, then moved"));
            }
        }
    }

    #[test]
    fn a_folder_deleted_after_an_interrupted_apply_is_published_as_deleted() {
        for (tree, earlier_build) in TREES.into_iter().flat_map(|t| [(t, false), (t, true)]) {
            let case = format!("{tree:?}, earlier build {earlier_build}");
            let mut ops = tree.phone_ops();
            let folded = format!("G{MAX_GROUP_DEPTH}");
            let url = "https://keeper.example/";
            match tree {
                Tree::Pinned => {
                    let pin = json!({
                        "g": "G0", "u": url, "t": null, "i": null, "ti": "", "pos": "o",
                    });
                    ops.push(("pin:t:k4".to_owned(), pin));
                    ops.push(("pinn:t:k4".to_owned(), json!({"g": folded})));
                }
                Tree::OpenTabs => {
                    let tab = json!({
                        "u": url, "t": "", "pos": "o", "g": folded, "a": now_ms() - 60_000,
                    });
                    ops.push(("otab:t:keeper".to_owned(), tab));
                }
            }
            let to_the_top = phone_moves_level_one_to_top(tree, &ops);
            let mut synced = a_mac_that_just_synced(tree, ops);
            synced.run(Step::Quit);
            synced.mac.engine.hooks.lock().launch = Some("the next day".to_owned());
            synced.cycle();
            let a_day_on = now_ms() + UNSEEN_KEPT_MS;
            let was = std::mem::replace(&mut synced._clock, SteppedClock::from(a_day_on));
            std::mem::forget(was);
            synced.cycle();
            if earlier_build {
                synced.run(Step::Upgrade);
            }
            synced.quit_while_applying(to_the_top);
            assert!(synced.local(MAX_GROUP_DEPTH + 1).is_some(), "{case}");
            synced.run(Step::DeleteDeepestShown);
            assert_eq!(synced.deleted_from, MAX_GROUP_DEPTH + 1, "{case}");
            assert!(synced.local(MAX_GROUP_DEPTH).is_some(), "{case}");
            synced.mac.cycles(3);
            synced.check(&case);
        }
    }

    #[test]
    fn a_second_move_after_a_quit_while_applying_keeps_the_folded_folders() {
        for tree in TREES {
            for earlier_build in [false, true] {
                for sync_first in [false, true] {
                    let case =
                        format!("{tree:?}, earlier build {earlier_build}, sync first {sync_first}");
                    let ops = tree.phone_ops();
                    let to_the_top = phone_moves_level_one_to_top(tree, &ops);
                    let mut synced = a_mac_that_just_synced(tree, ops);
                    synced.cycle();
                    synced.quit_while_applying(to_the_top);
                    if earlier_build {
                        synced.forget_folds_like_an_earlier_build();
                    }
                    if sync_first {
                        synced.cycle();
                    }
                    synced.move_folder("G2", None);
                    assert!(synced.moved, "{case}");
                    synced.mac.cycles(3);
                    assert_eq!(synced.deleted(3..LEVELS), Vec::<usize>::new(), "{case}");
                    assert_eq!(
                        synced.record(tree.deep_page())["g"],
                        json!(format!("G{}", LEVELS - 1)),
                        "{case}: the deepest page stays in its folder"
                    );
                }
            }
        }
    }

    #[test]
    fn closing_the_window_keeps_the_folded_pinned_folders() {
        let mut synced = a_mac_that_just_synced_a_phones_deep_tree(Tree::Pinned);
        synced.mac.cycles(1);
        for window in synced.windows() {
            assert!(synced.edit(Action::CloseWindow { window }));
        }
        synced.mac.cycles(3);
        synced.check("closed");
        synced.run(Step::Quit);
        synced.mac.cycles(2);
        synced.check("closed, then quit");
    }

    #[test]
    fn a_tree_can_move_deeper_only_after_its_second_level_moves_to_the_top() {
        for tree in TREES {
            let mut synced = a_mac_that_just_synced_a_phones_deep_tree(tree);
            synced.run(Step::MoveTreeDeeper);
            synced.cycle();
            assert!(!synced.sent_a_move);
            synced.run(Step::MoveSecondLevelToTop);
            synced.run(Step::MoveTreeDeeper);
            let root = synced.local(1).unwrap();
            let other = synced.group("Other").unwrap();
            let state = synced.mac.store.snapshot();
            assert_eq!(state.groups[&root].parent_id.as_ref(), Some(&other));
            synced.mac.cycles(3);
            synced.check(&format!("{tree:?}"));
        }
    }

    #[test]
    fn no_order_of_moves_quits_and_window_changes_deletes_a_folder_that_was_not_deleted() {
        for tree in TREES {
            for first in STEPS {
                for sync_between in [false, true] {
                    for second in STEPS {
                        let mut synced = a_mac_that_just_synced_a_phones_deep_tree(tree);
                        synced.run(first);
                        if sync_between {
                            synced.run(Step::Cycle);
                        }
                        synced.run(second);
                        synced.mac.cycles(3);
                        synced.check(&format!("{tree:?} {first:?} {sync_between} {second:?}"));
                    }
                }
            }
        }
    }
}
