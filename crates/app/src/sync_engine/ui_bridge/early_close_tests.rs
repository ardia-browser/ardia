use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{AppCoordinator, SharedFolders, SyncEngine, install, shutdown_by};
use state::actions::{Action, NewTab, ProfilePatch};
use state::persistence::{DataDir, session};
use state::windows::WindowKind;
use state::{BrowserState, BrowserStore, IdGen, ProfileId, TabId, WindowId};
use sync::keys::FileKeyStore;

const GIVE_UP: Duration = Duration::from_secs(60);
const THREE_WEEKS: i64 = 21 * 86_400_000;
const CLOSED: &str = "https://closed.example/";
const GROUPED: &str = "https://grouped.example/";
const PINNED: &str = "https://pinned.example/";
const KEPT: &str = "https://kept.example/";

fn prepared(data: &Path, store: &Arc<BrowserStore>) -> Arc<SyncEngine> {
    let engine = SyncEngine::with_parts(
        data,
        true,
        store.clone(),
        None,
        Box::new(FileKeyStore::new(data)),
        Arc::new(sync::vault::PlainFolders),
        "early-close".into(),
        Default::default(),
    );
    engine.prepare();
    engine
}

fn launched(data: &Path, store: &Arc<BrowserStore>) -> Arc<AppCoordinator> {
    AppCoordinator::new(
        store.clone(),
        Arc::new(engine::MockBrowserEngine::started()),
        crate::CoordinatorConfig {
            data_dir: Some(data.to_owned()),
            scratch: true,
            ..Default::default()
        },
    )
}

fn sync_open_tabs(store: &BrowserStore, profile: &ProfileId) {
    store
        .dispatch(Action::UpdateProfile {
            profile: profile.clone(),
            patch: ProfilePatch {
                sync_tabs: Some(true),
                ..Default::default()
            },
        })
        .unwrap();
}

fn window(store: &BrowserStore, profile: &ProfileId) -> WindowId {
    store
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(profile.clone()),
            url: Some(KEPT.into()),
            frame: None,
        })
        .unwrap()
        .window
        .unwrap()
}

fn open(store: &BrowserStore, window: &WindowId, url: &str) -> TabId {
    store
        .dispatch(Action::NewTab {
            window: window.clone(),
            tab: NewTab {
                url: Some(url.into()),
                ..Default::default()
            },
        })
        .unwrap()
        .tab
        .unwrap()
}

fn close(store: &BrowserStore, tabs: &[&TabId]) {
    store
        .dispatch(Action::CloseTabs {
            tabs: tabs.iter().map(|tab| (*tab).clone()).collect(),
            last_closes_window: false,
        })
        .unwrap();
}

fn count(store: &BrowserStore, url: &str) -> usize {
    store.read(|state| state.tabs.values().filter(|tab| tab.url == url).count())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Close,
    Undo,
    CloseMore,
    Prepare,
    Install,
    Sync,
}

const STEPS: [Step; 6] = [
    Step::Close,
    Step::Undo,
    Step::CloseMore,
    Step::Prepare,
    Step::Install,
    Step::Sync,
];

const ORDERS: usize = 189;
const AT_ONCE: usize = 4;

impl Step {
    fn needs(self) -> Option<Step> {
        match self {
            Step::Undo => Some(Step::Close),
            Step::Install => Some(Step::Prepare),
            Step::Sync => Some(Step::Install),
            Step::Close | Step::CloseMore | Step::Prepare => None,
        }
    }
}

fn every_order(so_far: &[Step], orders: &mut Vec<Vec<Step>>) {
    orders.push(so_far.to_vec());
    for step in STEPS {
        let possible = step.needs().is_none_or(|needed| so_far.contains(&needed));
        if possible && !so_far.contains(&step) {
            every_order(&[so_far, &[step]].concat(), orders);
        }
    }
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct Synced {
    root: tempfile::TempDir,
    saved: tempfile::TempDir,
    store: Arc<BrowserStore>,
    at_first: Arc<BrowserState>,
    closed: TabId,
    grouped: TabId,
    pinned: TabId,
}

impl Synced {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let (data, folder) = (root.path().join("data"), root.path().join("folder"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        let store = Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch("old")));
        let profile = store.snapshot().last_active_profile();
        let window = window(&store, &profile);
        let closed = open(&store, &window, CLOSED);
        open(&store, &window, CLOSED);
        let pinned = open(&store, &window, PINNED);
        store
            .dispatch(Action::SetPin {
                tab: pinned.clone(),
                pin: Some(state::model::TabPin::Row),
            })
            .unwrap();
        let grouped = open(&store, &window, GROUPED);
        store
            .dispatch(Action::GroupTabs {
                tabs: vec![grouped.clone()],
                name: "Group".into(),
                pinned: false,
            })
            .unwrap();
        let engine = prepared(&data, &store);
        engine.turn_on(folder.to_str().unwrap()).unwrap();
        engine.run_cycle_now(false, false);
        sync_open_tabs(&store, &profile);
        assert!(engine.set_open_tabs_synced(&profile, true));
        for _ in 0..3 {
            engine.run_cycle_now(false, false);
        }
        assert!(engine.shutdown());
        let saved = tempfile::tempdir().unwrap();
        copy_tree(root.path(), saved.path());
        Self {
            root,
            saved,
            at_first: store.snapshot(),
            store,
            closed,
            grouped,
            pinned,
        }
    }

    fn data(&self) -> PathBuf {
        self.root.path().join("data")
    }

    fn rewind(&mut self) {
        for dir in ["data", "folder"] {
            let dir = self.root.path().join(dir);
            std::fs::remove_dir_all(dir).unwrap();
        }
        copy_tree(self.saved.path(), self.root.path());
        self.start_from(&self.at_first.clone(), "update");
    }

    fn restart(&mut self) {
        self.start_from(&self.store.snapshot(), "again");
    }

    fn start_from(&mut self, session: &BrowserState, launch: &str) {
        let data = self.data();
        std::fs::write(data.join("session.json"), session.session_json()).unwrap();
        let now = state::store::now_ms() + THREE_WEEKS;
        let loaded = session::load(&DataDir::new(&data), Default::default(), now, |session| {
            BrowserState::hydrate(session, now)
        });
        assert_eq!(loaded.report.dropped_rows, 0);
        self.store = Arc::new(BrowserStore::in_memory(
            loaded.value,
            IdGen::with_launch(launch),
        ));
    }

    fn undo(&self) {
        let entry = self.store.read(|state| {
            let mut closed = state.closed.tabs.iter();
            closed
                .find(|entry| entry.tab_id.as_ref() == Some(&self.closed))
                .map(|entry| entry.id.clone())
        });
        self.store
            .dispatch(Action::RestoreClosed {
                id: entry.unwrap(),
                window: None,
            })
            .unwrap();
    }

    fn open_tabs(&self) -> [usize; 4] {
        [CLOSED, GROUPED, PINNED, KEPT].map(|url| count(&self.store, url))
    }
}

fn orders_that_go_wrong(orders: &[Vec<Step>]) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut synced = Synced::new();
    let data = synced.data();
    for steps in orders {
        synced.rewind();
        let app = launched(&data, &synced.store);
        let mut engine = None;
        for step in steps {
            match step {
                Step::Close => close(&synced.store, &[&synced.closed]),
                Step::Undo => synced.undo(),
                Step::CloseMore => close(&synced.store, &[&synced.grouped, &synced.pinned]),
                Step::Prepare => engine = Some(prepared(&data, &synced.store)),
                Step::Install => {
                    let store = synced.store.clone();
                    let shared = SharedFolders::new(&data, true, store, app.weak());
                    install(&app, engine.clone().unwrap(), shared);
                }
                Step::Sync => engine.as_ref().unwrap().run_cycle_now(false, false),
            }
        }
        let did = |step| usize::from(steps.contains(&step));
        let wanted = [
            2 - did(Step::Close) + did(Step::Undo),
            1 - did(Step::CloseMore),
            1,
            1,
        ];
        let at_quit = synced.open_tabs();
        assert!(shutdown_by(&app, Instant::now() + GIVE_UP).succeeded);
        drop((app, engine));
        synced.restart();
        let next = prepared(&data, &synced.store);
        for _ in 0..3 {
            next.run_cycle_now(false, false);
        }
        let restarted = synced.open_tabs();
        if (at_quit, restarted) != (wanted, wanted) {
            wrong.push(format!(
                "{steps:?}: {at_quit:?}, then {restarted:?}, not {wanted:?}"
            ));
        }
        assert!(next.shutdown());
    }
    wrong
}

#[test]
fn a_closed_tab_stays_closed_in_every_order_of_closing_loading_syncing_and_quitting() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let carried = crate::control_scope::ControlScope::current();
    let mut orders = Vec::new();
    every_order(&[], &mut orders);
    assert_eq!(orders.len(), ORDERS);
    let wrong = parking_lot::Mutex::new(Vec::new());
    std::thread::scope(|threads| {
        for part in orders.chunks(ORDERS.div_ceil(AT_ONCE)) {
            let (carried, wrong) = (&carried, &wrong);
            threads.spawn(move || {
                let _scope = carried.enter();
                let found = orders_that_go_wrong(part);
                wrong.lock().extend(found);
            });
        }
    });
    let wrong = wrong.into_inner();
    assert!(wrong.is_empty(), "{} orders: {wrong:#?}", wrong.len());
}

#[test]
fn a_quit_before_sync_loads_adds_only_the_tabs_that_left_to_the_waiting_document() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let data = tempfile::tempdir().unwrap();
    let store = Arc::new(crate::test_fixtures::fresh_store(IdGen::with_launch(
        "waiting",
    )));
    let profile = store.snapshot().last_active_profile();
    let other = ProfileId::new("other");
    store
        .dispatch(Action::CreateProfileAs {
            id: other.clone(),
            name: "Other".into(),
            color: None,
            icon: None,
        })
        .unwrap();
    sync_open_tabs(&store, &profile);
    let scope = sync::profile_scope("link");
    let path = data.path().join("sync.json");
    let mut doc = serde_json::json!({
        "v": 1, "enabled": true, "deviceId": "locked", "unknown": true,
        "profiles": {profile.as_str(): {"syncId": "link", "enabled": true}},
        "tabCloses": {&scope: ["earlier"]},
    });
    std::fs::write(&path, doc.to_string()).unwrap();
    let window = window(&store, &profile);
    let [cleaned, closed, moved] = std::array::from_fn(|_| open(&store, &window, CLOSED));
    let app = launched(data.path(), &store);
    let later = open(&store, &window, CLOSED);
    store
        .dispatch(Action::CleanUpTabs {
            tabs: vec![cleaned.clone()],
        })
        .unwrap();
    assert!(!store.snapshot().tabs.contains_key(&cleaned));
    assert!(app.bridge.lock().sync_init.choices.is_empty());
    close(&store, &[&closed]);
    store
        .dispatch(Action::MoveTabsToProfile {
            tabs: vec![moved.clone()],
            profile: other,
            before: None,
            background: true,
        })
        .unwrap();
    close(&store, &[&later]);
    assert_eq!(app.bridge.lock().sync_init.choices.len(), 1);
    assert!(shutdown_by(&app, Instant::now() + GIVE_UP).succeeded);
    doc["tabCloses"][&scope] = serde_json::json!(["earlier", closed, moved, later]);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(saved, doc);
}
