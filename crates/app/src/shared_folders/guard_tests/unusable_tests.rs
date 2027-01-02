use std::collections::{BTreeSet, HashSet, VecDeque};

use super::startup_tests::refusal;
use super::*;
use crate::control_ops::shared_folders::FolderGuard;

fn folders_of(mac: &Mac) -> Arc<SharedFolders> {
    crate::sync_engine::ui_bridge::shared_folders(&mac.app).unwrap()
}

#[test]
fn the_ardia_command_leaves_pinned_folders_alone_until_the_list_can_be_used_again() {
    let _scope = crate::control_scope::ControlScope::isolated();
    let (mac, held) = mac("unusable-list", true);
    let doc = mac._data.path().join(DOC);
    let good = std::fs::read(&doc).unwrap();
    std::fs::write(&doc, "{").unwrap();
    held.unwrap().let_go();
    mac.pump_until(|mac| crate::sync_engine::ui_bridge::shared_folders(&mac.app).is_some());
    mac.app
        .answer_control("profiles.create", &json!({"name":"Work"}))
        .unwrap();
    let (tab, group) = (mac.members[0].as_str(), mac.group.as_str());
    let rename = json!({"ops":[{"op":"group.update","group":group,"name":"Changed"}]});
    let refusals = || {
        let batch = mac.app.answer_control("apply", &rename).unwrap();
        let error = &batch["error"];
        let text = |name: &str| error[name].as_str().unwrap_or_default().to_owned();
        let mut found = vec![(text("code"), text("message"))];
        for (method, params) in [
            ("close_tab", json!({"tab":tab})),
            ("pins.createFolder", json!({"tabs":[tab]})),
            (
                "airTraffic.setFallback",
                json!({"profile":"default","group":mac.key,"open":"tab"}),
            ),
        ] {
            let error = mac.app.answer_control(method, &params).unwrap_err();
            found.push((error.code.to_string(), error.message));
        }
        found
    };
    for (code, message) in refusals() {
        assert_eq!(code, "refused", "{message}");
        assert!(message.contains(&*doc.to_string_lossy()), "{message}");
        assert!(message.contains("it is damaged"), "{message}");
        assert!(!message.contains("try again"), "{message}");
    }
    let list = || mac.app.answer_control("sharedFolders.list", &json!({}));
    let unknown = list().unwrap_err();
    assert_eq!(unknown.code, "failed", "{}", unknown.message);
    assert_eq!(std::fs::read(&doc).unwrap(), b"{");

    std::fs::write(&doc, good).unwrap();
    folders_of(&mac).load_again_if_unusable();
    assert!(mac.bound());
    assert_eq!(list().unwrap().as_array().unwrap().len(), 1);
    for (code, message) in refusals() {
        assert_eq!(code, "refused", "{message}");
        assert!(message.contains("sidebar"), "{message}");
    }
    let navigate = json!({"tab":tab,"url":"https://safe.example/"});
    mac.app.answer_control("tabs.navigate", &navigate).unwrap();
    let state = mac.app.store.snapshot();
    assert_eq!(state.groups[&mac.group].name, "Team Links");
    let close = mac.app.answer_control("close_tab", &json!({"tab":tab}));
    refusal(close.unwrap_err(), false, "close_tab");
    mac.app.begin_shutdown();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Saved {
    Shared,
    Empty,
    Gone,
    Damaged,
    BadEntry,
    Newer,
    TooBig,
    CantOpen,
}

const SAVED: [Saved; 8] = [
    Saved::Shared,
    Saved::Empty,
    Saved::Gone,
    Saved::Damaged,
    Saved::BadEntry,
    Saved::Newer,
    Saved::TooBig,
    Saved::CantOpen,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct OnDisk {
    saved: Saved,
    backup: bool,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Put(OnDisk),
    LoadAgain,
    Share,
    Unshare,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Model {
    disk: OnDisk,
    shares: Option<bool>,
    quit: bool,
}

impl Model {
    fn read(&mut self, gone: Option<bool>) {
        let restores = matches!(self.disk.saved, Saved::Damaged | Saved::BadEntry);
        if restores && self.disk.backup {
            self.disk.saved = Saved::Shared;
        }
        self.shares = match self.disk.saved {
            Saved::Shared => Some(true),
            Saved::Empty => Some(false),
            Saved::Gone => gone,
            _ => None,
        };
    }

    fn launch(disk: OnDisk) -> Self {
        let mut model = Self {
            disk,
            shares: None,
            quit: false,
        };
        model.read(Some(false));
        model
    }

    fn take(&mut self, step: Step) {
        match step {
            Step::Put(disk) => self.disk = disk,
            Step::LoadAgain if self.shares.is_none() && !self.quit => self.read(None),
            Step::Quit => self.quit = true,
            Step::LoadAgain | Step::Share | Step::Unshare => {}
        }
    }
}

struct Launch {
    data: tempfile::TempDir,
    store: Arc<BrowserStore>,
    shared: (GroupId, String),
    local: (GroupId, String),
}

impl Launch {
    fn new() -> Self {
        let (store, window) = round_tests::mac("unusable-states");
        let [shared, local] = [(), ()].map(|()| {
            let group = round_tests::shared_group(&store, &window, &[("A", "https://a.example/")]);
            let key = store.snapshot().groups[&group].pin_key().to_owned();
            (group, key)
        });
        Self {
            data: tempfile::tempdir().unwrap(),
            store,
            shared,
            local,
        }
    }

    fn doc(&self) -> PathBuf {
        self.data.path().join(DOC)
    }

    fn put(&self, disk: OnDisk) {
        let doc = self.doc();
        let backup = ::fs::durable::backup_path(&doc).unwrap();
        for old in [&doc, &backup] {
            let _ = std::fs::remove_file(old);
        }
        let entry = json!({"path":"/shared","base":[],"addedAt":1});
        let listed = |folders: Value, version: u64| {
            json!({"folders":{"default":folders},"version":version}).to_string()
        };
        let good = listed(json!({self.shared.1.as_str(): entry}), DOC_VERSION);
        if disk.backup {
            std::fs::write(&backup, &good).unwrap();
        }
        let text = match disk.saved {
            Saved::Shared => good,
            Saved::Empty => listed(json!({}), DOC_VERSION),
            Saved::Damaged => "{".to_owned(),
            Saved::BadEntry => listed(json!({self.shared.1.as_str(): {"base":[]}}), DOC_VERSION),
            Saved::Newer => listed(json!({}), DOC_VERSION + 1),
            Saved::Gone => return,
            Saved::TooBig => {
                let file = std::fs::File::create(&doc).unwrap();
                return file.set_len(MAX_DOC_BYTES + 1).unwrap();
            }
            Saved::CantOpen => return std::os::unix::fs::symlink(&doc, &doc).unwrap(),
        };
        std::fs::write(&doc, text).unwrap();
    }

    fn check(&self, folders: &Arc<SharedFolders>, model: Model, path: &str) {
        let guard = FolderGuard::of(folders);
        let state = self.store.snapshot();
        let guarded = [&self.shared, &self.local].map(|(group, _)| guard.protects(&state, group));
        assert_eq!(
            guarded,
            [model.shares != Some(false), model.shares.is_none()],
            "{path}"
        );
        let message = guard.message("the folder is shared".into());
        let names_file = message.contains(&*self.doc().to_string_lossy());
        assert_eq!(names_file, model.shares.is_none(), "{path}: {message}");
        assert_eq!(folders.unusable().is_some(), model.shares.is_none());
    }

    fn change(&self, folders: &SharedFolders, step: Step) -> bool {
        let profile = ProfileId::new("default");
        match step {
            Step::Share => folders.bind(&profile, &self.local.1, "/added", None),
            _ => folders.unbind(&profile, &self.shared.1),
        }
    }
}

fn walk(launch: &Launch, first: OnDisk, steps: &[Step]) -> Model {
    let path = format!("{first:?} {steps:?}");
    launch.put(first);
    let store = launch.store.clone();
    let folders = SharedFolders::new(launch.data.path(), true, store, Weak::new());
    let mut model = Model::launch(first);
    launch.check(&folders, model, &path);
    for step in steps {
        match step {
            Step::Put(disk) => launch.put(*disk),
            Step::LoadAgain => folders.load_again_if_unusable(),
            Step::Quit => folders.stop(),
            Step::Share | Step::Unshare => {
                let before = std::fs::read(launch.doc()).ok();
                assert!(!launch.change(&folders, *step), "{path}: it says it saved");
                assert_eq!(std::fs::read(launch.doc()).ok(), before, "{path}");
            }
        }
        model.take(*step);
        launch.check(&folders, model, &path);
    }
    model
}

#[test]
fn no_order_of_failures_and_loads_passes_a_shared_folder_for_a_local_one() {
    let disks = || {
        let each = |saved| [false, true].map(|backup| OnDisk { saved, backup });
        SAVED.into_iter().flat_map(each)
    };
    let launch = Launch::new();
    let mut seen = HashSet::new();
    let mut left: VecDeque<(OnDisk, Vec<Step>)> = disks().map(|disk| (disk, vec![])).collect();
    while let Some((first, steps)) = left.pop_front() {
        let model = walk(&launch, first, &steps);
        if !seen.insert(model) {
            continue;
        }
        let refused = model.shares.is_none() || model.quit;
        let changes = [Step::Share, Step::Unshare];
        let next = disks()
            .map(Step::Put)
            .chain([Step::LoadAgain, Step::Quit])
            .chain(changes.into_iter().filter(|_| refused));
        left.extend(next.map(|step| {
            let steps = [steps.as_slice(), &[step]].concat();
            (first, steps)
        }));
    }
    let shares: BTreeSet<_> = seen.iter().map(|model| model.shares).collect();
    assert_eq!(shares.len(), 3);
    assert_eq!(
        seen.len(),
        SAVED.len() * 2 * 3 * 2,
        "every state is reached"
    );
}
