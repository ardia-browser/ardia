use ardia_state::actions::{Action, NewTab, Outcome, PageUpdate, Topics};
use ardia_state::ids::{IdGen, ProfileId, TabId, WindowId};
use ardia_state::model::TabPin;
use ardia_state::persistence::DataDir;
use ardia_state::persistence::session::{LoadOptions, SessionData};
use ardia_state::state::BrowserState;
use ardia_state::store::{BrowserStore, Interest, Subscription, Update};
use ardia_state::windows::WindowKind;
use parking_lot::Mutex;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashSet;
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const T0: i64 = 1_795_624_452_665;
const STEP_MS: i64 = 1_000;
const PINNED_PER_PROFILE: usize = 8;
const TILES_PER_PROFILE: usize = 4;
const GROUP_SIZE: usize = 10;
const TOUCHED_WINDOWS_CAP: usize = 64;
const TICKS_PER_LOAD: usize = 20;
const NEW_TAB_EVERY_ROUNDS: usize = 5;

struct CountingAllocator;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
    static ALLOCATED_BYTES: Cell<u64> = const { Cell::new(0) };
}

fn note_allocation(bytes: usize) {
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
    let _ = ALLOCATED_BYTES.try_with(|total| total.set(total.get() + bytes as u64));
}

fn allocations_on_this_thread() -> (u64, u64) {
    (
        ALLOCATIONS.try_with(Cell::get).unwrap_or(0),
        ALLOCATED_BYTES.try_with(Cell::get).unwrap_or(0),
    )
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note_allocation(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

static TIMING_TURN: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug)]
struct Scale {
    profiles: usize,
    tabs_per_profile: usize,
    windows: usize,
    iters: usize,
    persist: bool,
    owned: bool,
}

impl Scale {
    fn from_env() -> Scale {
        Scale {
            profiles: env_usize("PROFILES", 3),
            tabs_per_profile: env_usize("TABS", 400),
            windows: env_usize("WINDOWS", 1),
            iters: env_usize("ITERS", 2000),
            persist: env_usize("PERSIST", 0) != 0,
            owned: env_usize("OWNED", 0) != 0,
        }
        .checked()
    }

    fn small(windows: usize, persist: bool, owned: bool) -> Scale {
        Scale {
            profiles: 2,
            tabs_per_profile: 24,
            windows,
            iters: 6,
            persist,
            owned,
        }
        .checked()
    }

    fn checked(self) -> Scale {
        assert!(self.profiles >= 1, "PROFILES must be at least 1");
        assert!(self.windows >= 1, "WINDOWS must be at least 1");
        assert!(self.iters >= 1, "ITERS must be at least 1");
        assert!(
            self.tabs_per_profile > PINNED_PER_PROFILE + 1,
            "TABS must leave at least two unpinned tabs beside the {PINNED_PER_PROFILE} pins"
        );
        self
    }

    fn path(self) -> &'static str {
        match (self.owned, self.persist) {
            (true, _) => "owned",
            (false, true) => "store+persist",
            (false, false) => "store",
        }
    }

    fn describe(self) -> String {
        format!(
            "path={}\tprofiles={}\ttabs_per_profile={}\twindows={}",
            self.path(),
            self.profiles,
            self.tabs_per_profile,
            self.windows
        )
    }
}

fn env_usize(name: &str, default: usize) -> usize {
    match std::env::var(name) {
        Ok(value) => value
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("{name}={value} is not a whole number")),
        Err(_) => default,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    ProgressTick,
    Title,
    Loading,
    ActivateTab,
    CycleTab,
    Navigation,
    CmdTAndCmdW,
    SwitchProfile,
    MixedRound,
}

impl Phase {
    const ALL: [Phase; 9] = [
        Phase::ProgressTick,
        Phase::Title,
        Phase::Loading,
        Phase::ActivateTab,
        Phase::CycleTab,
        Phase::Navigation,
        Phase::CmdTAndCmdW,
        Phase::SwitchProfile,
        Phase::MixedRound,
    ];
}

struct Samples {
    label: &'static str,
    times: Vec<Duration>,
    allocations: u64,
    bytes: u64,
}

impl Samples {
    fn new(label: &'static str, capacity: usize) -> Samples {
        Samples {
            label,
            times: Vec::with_capacity(capacity),
            allocations: 0,
            bytes: 0,
        }
    }

    fn time<R>(&mut self, op: impl FnOnce() -> R) -> R {
        let (allocations_before, bytes_before) = allocations_on_this_thread();
        let started = Instant::now();
        let out = op();
        let elapsed = started.elapsed();
        let (allocations_after, bytes_after) = allocations_on_this_thread();
        self.allocations += allocations_after - allocations_before;
        self.bytes += bytes_after - bytes_before;
        self.times.push(elapsed);
        out
    }

    fn report(mut self, scale: Scale, total_tabs: usize) {
        self.times.sort_unstable();
        let n = self.times.len();
        let micros_at =
            |percent: usize| self.times[(n * percent / 100).min(n - 1)].as_secs_f64() * 1e6;
        let mean = self.times.iter().sum::<Duration>().as_secs_f64() * 1e6 / n as f64;
        println!(
            "store_scale\t{}\ttotal_tabs={total_tabs}\tphase={}\tn={n}\tmedian_us={:.2}\tp10_us={:.2}\tp90_us={:.2}\tmean_us={:.2}\tallocs_per_op={:.1}\tbytes_per_op={:.0}",
            scale.describe(),
            self.label,
            micros_at(50),
            micros_at(10),
            micros_at(90),
            mean,
            self.allocations as f64 / n as f64,
            self.bytes as f64 / n as f64,
        );
    }
}

type HeldSnapshots = Arc<Mutex<Vec<Option<Arc<BrowserState>>>>>;

struct AppListeners {
    _subscriptions: Vec<Subscription>,
    ui_updates: Vec<mpsc::Receiver<Topics>>,
    held: HeldSnapshots,
}

impl AppListeners {
    fn subscribe(store: &BrowserStore, windows: &[WindowId]) -> AppListeners {
        let mut subscriptions = Vec::new();
        let mut ui_updates = Vec::new();
        let touched: Arc<Mutex<HashSet<WindowId>>> = Arc::default();
        subscriptions.push(store.subscribe(
            Interest::Topics(Topics::ALL),
            move |update: &Update| {
                let mut touched = touched.lock();
                touched.extend(update.changes.windows.iter().cloned());
                for tab in &update.changes.tabs {
                    if let Some(tab) = update.state.tab(tab.as_str()) {
                        touched.insert(tab.window_id.clone());
                    }
                }
                if touched.len() > TOUCHED_WINDOWS_CAP {
                    touched.clear();
                }
            },
        ));
        let held: HeldSnapshots = Arc::new(Mutex::new(vec![None; windows.len()]));
        for (index, window) in windows.iter().enumerate() {
            let (sender, receiver) = mpsc::channel::<Topics>();
            ui_updates.push(receiver);
            let held = Arc::clone(&held);
            subscriptions.push(store.subscribe(
                Interest::Topics(Topics::ALL),
                move |update: &Update| {
                    let _ = sender.send(update.changes.topics);
                    let previous = held.lock()[index].replace(Arc::clone(&update.state));
                    drop(previous);
                },
            ));
            let window_updates = Arc::new(AtomicUsize::new(0));
            subscriptions.push(store.subscribe(Interest::Window(window.clone()), move |_| {
                window_updates.fetch_add(1, Ordering::Relaxed);
            }));
        }
        let seen = Arc::new(AtomicUsize::new(0));
        for topics in [
            Topics::TABS | Topics::WINDOWS | Topics::SPLITS,
            Topics::TABS | Topics::WINDOWS | Topics::FOCUS | Topics::PROFILES,
            Topics::FOCUS | Topics::WINDOWS,
            Topics::CHROME | Topics::WINDOWS | Topics::FOCUS,
            Topics::SETTINGS,
            Topics::ALL,
        ] {
            let seen = Arc::clone(&seen);
            subscriptions.push(store.subscribe(
                Interest::Topics(topics),
                move |update: &Update| {
                    seen.fetch_add(update.changes.tabs.len() + 1, Ordering::Relaxed);
                },
            ));
        }
        store.on_commit(|state| {
            black_box(state.settings.cli_control);
        });
        store.carry_with_each_update(|| None, |_, run| run());
        AppListeners {
            _subscriptions: subscriptions,
            ui_updates,
            held,
        }
    }

    fn drain(&self) {
        for updates in &self.ui_updates {
            black_box(
                updates
                    .try_iter()
                    .fold(Topics::NONE, |all, topics| all | topics),
            );
        }
    }
}

struct OwnedState {
    state: Mutex<BrowserState>,
    ids: IdGen,
    now: AtomicI64,
}

struct Bench {
    store: BrowserStore,
    owned: Option<OwnedState>,
    listeners: Option<AppListeners>,
    windows: Vec<WindowId>,
    profiles: Vec<ProfileId>,
    _data_dir: Option<tempfile::TempDir>,
}

impl Bench {
    fn build(scale: Scale) -> Bench {
        let (store, data_dir) = if scale.persist {
            let dir = tempfile::Builder::new()
                .prefix("ardia-store-scale")
                .tempdir()
                .expect("a temporary data dir");
            let (store, _report) =
                BrowserStore::open(DataDir::new(dir.path()), LoadOptions::default())
                    .expect("the store opens on an empty data dir");
            (store, Some(dir))
        } else {
            let clock = AtomicI64::new(T0);
            let store = BrowserStore::in_memory_with_clock(
                BrowserState::from_session(SessionData::fresh(LoadOptions::default()), T0),
                IdGen::with_launch("store-scale"),
                move || clock.fetch_add(STEP_MS, Ordering::Relaxed),
            );
            (store, None)
        };
        let mut bench = Bench {
            store,
            owned: None,
            listeners: None,
            windows: Vec::new(),
            profiles: Vec::new(),
            _data_dir: data_dir,
        };
        bench.populate(scale);
        if scale.owned {
            bench.owned = Some(OwnedState {
                state: Mutex::new((*bench.store.snapshot()).clone()),
                ids: IdGen::with_launch("store-scale-owned"),
                now: AtomicI64::new(T0 + 1_000_000_000),
            });
        } else {
            bench.listeners = Some(AppListeners::subscribe(&bench.store, &bench.windows));
        }
        bench
    }

    fn populate(&mut self, scale: Scale) {
        self.profiles
            .push(self.store.snapshot().profile_order[0].clone());
        for index in 1..scale.profiles {
            let id = ProfileId::new(format!("p{index}"));
            self.dispatch(Action::CreateProfileAs {
                id: id.clone(),
                name: format!("Profile {index}"),
                color: None,
                icon: None,
            });
            self.profiles.push(id);
        }
        let several_windows = scale.windows > 1;
        for index in 0..scale.windows {
            let profile =
                several_windows.then(|| self.profiles[index % self.profiles.len()].clone());
            let window = self
                .dispatch(Action::OpenWindow {
                    kind: WindowKind::Main,
                    profile,
                    url: None,
                    frame: None,
                })
                .window
                .expect("OpenWindow opens a window");
            self.windows.push(window);
        }
        let main = self.windows[0].clone();
        for (profile_index, profile) in self.profiles.clone().iter().enumerate() {
            let window = if several_windows {
                self.windows[profile_index % scale.windows].clone()
            } else {
                self.dispatch(Action::SwitchProfile {
                    window: main.clone(),
                    profile: profile.clone(),
                });
                main.clone()
            };
            self.fill_profile(&window, profile_index, scale.tabs_per_profile);
        }
        if !several_windows {
            self.dispatch(Action::SwitchProfile {
                window: main,
                profile: self.profiles[0].clone(),
            });
        }
    }

    fn fill_profile(&self, window: &WindowId, profile_index: usize, tabs_per_profile: usize) {
        let tabs: Vec<TabId> = (0..tabs_per_profile)
            .map(|index| {
                self.dispatch(Action::NewTab {
                    window: window.clone(),
                    tab: NewTab {
                        url: Some(format!(
                            "https://site{}.example.com/p{profile_index}/page/{index}",
                            index % 60
                        )),
                        background: true,
                        ..NewTab::default()
                    },
                })
                .tab
                .expect("NewTab opens a tab")
            })
            .collect();
        for chunk in tabs
            .chunks(GROUP_SIZE)
            .take(tabs_per_profile / (GROUP_SIZE * 2))
        {
            self.dispatch(Action::GroupTabs {
                tabs: chunk.to_vec(),
                name: format!("Group {}", chunk[0].as_str()),
                pinned: false,
            });
        }
        for (rank, tab) in tabs.iter().rev().take(PINNED_PER_PROFILE).enumerate() {
            self.dispatch(Action::SetPin {
                tab: tab.clone(),
                pin: Some(if rank < TILES_PER_PROFILE {
                    TabPin::TILE
                } else {
                    TabPin::Row
                }),
            });
        }
        for (index, tab) in tabs.iter().enumerate().step_by(3) {
            self.dispatch(Action::UpdatePage {
                tab: tab.clone(),
                update: PageUpdate {
                    title: Some(format!("Page {index} of profile {profile_index}")),
                    favicon: Some(Some(format!(
                        "https://site{}.example.com/favicon.ico",
                        index % 60
                    ))),
                    ..PageUpdate::default()
                },
            });
        }
    }

    fn dispatch(&self, action: Action) -> Outcome {
        match &self.owned {
            Some(owned) => {
                let now = owned.now.fetch_add(STEP_MS, Ordering::Relaxed);
                owned
                    .state
                    .lock()
                    .apply(action, now, &owned.ids)
                    .unwrap_or_else(|error| panic!("owned apply failed: {error}"))
            }
            None => self
                .store
                .dispatch(action)
                .unwrap_or_else(|error| panic!("store dispatch failed: {error}")),
        }
    }

    fn snapshot(&self) -> Arc<BrowserState> {
        match &self.owned {
            Some(owned) => Arc::new(owned.state.lock().clone()),
            None => self.store.snapshot(),
        }
    }

    fn drain_ui(&self) {
        if let Some(listeners) = &self.listeners {
            listeners.drain();
        }
    }

    fn unpinned_tabs(&self, window: &WindowId, profile: &ProfileId) -> Vec<TabId> {
        let state = self.snapshot();
        state.windows[window]
            .tab_ids
            .iter()
            .filter(|tab| state.tabs[*tab].profile_id == *profile && state.tabs[*tab].pin.is_none())
            .cloned()
            .collect()
    }

    fn active_tab(&self, window: &WindowId) -> TabId {
        self.snapshot()
            .active_tab(window.as_str())
            .map(|tab| tab.id.clone())
            .expect("the window has an active tab")
    }

    fn run(&self, phase: Phase, iters: usize) -> Vec<Samples> {
        let window = self.windows[0].clone();
        let profile = self.snapshot().windows[&window].profile_id.clone();
        let tabs = self.unpinned_tabs(&window, &profile);
        assert!(tabs.len() >= 2, "window 0 needs unpinned tabs to measure");
        let tabs_before = self.snapshot().tabs.len();
        let revision_before = self.store.revision();
        let rows = match phase {
            Phase::ProgressTick => vec![self.progress_ticks(&window, iters)],
            Phase::Title => vec![self.titles(&tabs, iters)],
            Phase::Loading => vec![self.loading_flips(&window, iters)],
            Phase::ActivateTab => vec![self.activations(&tabs, iters)],
            Phase::CycleTab => vec![self.cycles(&window, iters)],
            Phase::Navigation => vec![self.navigations(&window, iters)],
            Phase::CmdTAndCmdW => self.new_and_closed_tabs(&window, iters),
            Phase::SwitchProfile => vec![self.profile_switches(&window, iters)],
            Phase::MixedRound => vec![self.mixed_rounds(&window, &tabs, iters)],
        };
        if phase != Phase::SwitchProfile {
            assert_eq!(
                self.snapshot().tabs.len(),
                tabs_before,
                "{phase:?} leaves as many tabs as it found"
            );
        }
        if self.store.revision() != revision_before {
            self.assert_listeners_hold_latest();
        }
        rows
    }

    fn assert_listeners_hold_latest(&self) {
        let Some(listeners) = &self.listeners else {
            return;
        };
        let latest = self.store.snapshot();
        for held in listeners.held.lock().iter() {
            let held = held.as_ref().expect("every window listener saw an update");
            assert!(
                Arc::ptr_eq(held, &latest),
                "a window listener holds a stale snapshot"
            );
        }
    }

    fn timed_updates(
        &self,
        label: &'static str,
        iters: usize,
        mut next: impl FnMut(usize) -> Action,
    ) -> Samples {
        let mut samples = Samples::new(label, iters);
        for index in 0..iters {
            let action = next(index);
            samples.time(|| {
                self.dispatch(action);
            });
            self.drain_ui();
        }
        samples
    }

    fn progress_ticks(&self, window: &WindowId, iters: usize) -> Samples {
        let tab = self.active_tab(window);
        self.timed_updates("progress-tick", iters, |index| Action::UpdatePage {
            tab: tab.clone(),
            update: PageUpdate {
                progress: Some((index % 101) as f32 / 100.0),
                ..PageUpdate::default()
            },
        })
    }

    fn titles(&self, tabs: &[TabId], iters: usize) -> Samples {
        self.timed_updates("title", iters, |index| Action::UpdatePage {
            tab: tabs[(index * 13) % tabs.len()].clone(),
            update: PageUpdate {
                title: Some(format!("Inbox ({index})")),
                ..PageUpdate::default()
            },
        })
    }

    fn loading_flips(&self, window: &WindowId, iters: usize) -> Samples {
        let tab = self.active_tab(window);
        self.timed_updates("loading", iters, |index| Action::UpdatePage {
            tab: tab.clone(),
            update: PageUpdate {
                loading: Some(index.is_multiple_of(2)),
                can_go_back: Some(true),
                ..PageUpdate::default()
            },
        })
    }

    fn activations(&self, tabs: &[TabId], iters: usize) -> Samples {
        self.timed_updates("activate-tab", iters, |index| Action::ActivateTab {
            tab: tabs[(index * 37) % tabs.len()].clone(),
        })
    }

    fn cycles(&self, window: &WindowId, iters: usize) -> Samples {
        self.timed_updates("cycle-tab", iters, |_| Action::CycleTab {
            window: window.clone(),
            delta: 1,
        })
    }

    fn navigations(&self, window: &WindowId, iters: usize) -> Samples {
        let tab = self.active_tab(window);
        self.timed_updates("navigation", iters, |index| Action::UpdatePage {
            tab: tab.clone(),
            update: PageUpdate {
                url: Some(format!("https://news.example.com/story/{index}")),
                ..PageUpdate::default()
            },
        })
    }

    fn new_and_closed_tabs(&self, window: &WindowId, iters: usize) -> Vec<Samples> {
        let mut opens = Samples::new("cmd-t", iters);
        let mut closes = Samples::new("cmd-w", iters);
        for _ in 0..iters {
            let action = Action::NewTab {
                window: window.clone(),
                tab: NewTab::default(),
            };
            let tab = opens
                .time(|| self.dispatch(action).tab)
                .expect("Cmd-T opens a tab");
            self.drain_ui();
            let action = Action::CloseTabs {
                tabs: vec![tab],
                last_closes_window: false,
            };
            closes.time(|| {
                self.dispatch(action);
            });
            self.drain_ui();
        }
        vec![opens, closes]
    }

    fn profile_switches(&self, window: &WindowId, iters: usize) -> Samples {
        let samples = self.timed_updates("switch-profile", iters, |index| Action::SwitchProfile {
            window: window.clone(),
            profile: self.profiles[(index + 1) % self.profiles.len()].clone(),
        });
        self.dispatch(Action::SwitchProfile {
            window: window.clone(),
            profile: self.profiles[0].clone(),
        });
        self.drain_ui();
        samples
    }

    fn mixed_rounds(&self, window: &WindowId, tabs: &[TabId], iters: usize) -> Samples {
        let mut samples = Samples::new("mixed-round", iters);
        for round in 0..iters {
            samples.time(|| self.mixed_round(window, tabs, round));
            self.drain_ui();
        }
        samples
    }

    fn mixed_round(&self, window: &WindowId, tabs: &[TabId], round: usize) {
        let tab = tabs[(round * 37) % tabs.len()].clone();
        self.dispatch(Action::ActivateTab { tab: tab.clone() });
        for tick in 0..TICKS_PER_LOAD {
            self.dispatch(Action::UpdatePage {
                tab: tab.clone(),
                update: PageUpdate {
                    progress: Some(tick as f32 / TICKS_PER_LOAD as f32),
                    ..PageUpdate::default()
                },
            });
        }
        self.dispatch(Action::UpdatePage {
            tab: tabs[(round * 13) % tabs.len()].clone(),
            update: PageUpdate {
                title: Some(format!("Inbox ({round})")),
                ..PageUpdate::default()
            },
        });
        self.dispatch(Action::UpdatePage {
            tab,
            update: PageUpdate {
                loading: Some(round.is_multiple_of(2)),
                ..PageUpdate::default()
            },
        });
        if round.is_multiple_of(NEW_TAB_EVERY_ROUNDS) {
            let fresh = self
                .dispatch(Action::NewTab {
                    window: window.clone(),
                    tab: NewTab::default(),
                })
                .tab
                .expect("Cmd-T opens a tab");
            self.dispatch(Action::UpdatePage {
                tab: fresh.clone(),
                update: PageUpdate {
                    url: Some(format!("https://news.example.com/story/{round}")),
                    ..PageUpdate::default()
                },
            });
            self.dispatch(Action::UpdatePage {
                tab: fresh.clone(),
                update: PageUpdate {
                    title: Some(format!("Story {round}")),
                    favicon: Some(Some("https://news.example.com/favicon.ico".into())),
                    ..PageUpdate::default()
                },
            });
            self.dispatch(Action::CloseTabs {
                tabs: vec![fresh],
                last_closes_window: false,
            });
        }
    }
}

fn measure(phase: Phase) {
    let _turn = TIMING_TURN.lock();
    let scale = Scale::from_env();
    let started = Instant::now();
    let bench = Bench::build(scale);
    let snapshot = bench.snapshot();
    let total_tabs = snapshot.tabs.len();
    println!(
        "\nstore_scale\t{}\ttotal_tabs={total_tabs}\tphase=setup\tgroups={}\tsetup_ms={:.0}",
        scale.describe(),
        snapshot.groups.len(),
        started.elapsed().as_secs_f64() * 1e3
    );
    drop(snapshot);
    for samples in bench.run(phase, scale.iters) {
        samples.report(scale, total_tabs);
    }
}

macro_rules! store_scale_benches {
    ($($name:ident => $phase:expr),+ $(,)?) => {
        $(
            #[test]
            #[ignore = "@deevee47 until 2027-06-30: opt-in store-path timing, PROFILES=3 TABS=400 WINDOWS=1 ITERS=2000 PERSIST=0 OWNED=0 cargo test --release -p ardia-state --test store_scale -- --ignored --nocapture --test-threads=1, #10113"]
            fn $name() {
                measure($phase);
            }
        )+
    };
}

store_scale_benches! {
    store_scale_progress_tick => Phase::ProgressTick,
    store_scale_title => Phase::Title,
    store_scale_loading => Phase::Loading,
    store_scale_activate_tab => Phase::ActivateTab,
    store_scale_cycle_tab => Phase::CycleTab,
    store_scale_navigation => Phase::Navigation,
    store_scale_cmd_t_and_cmd_w => Phase::CmdTAndCmdW,
    store_scale_switch_profile => Phase::SwitchProfile,
    store_scale_mixed_round => Phase::MixedRound,
}

#[test]
fn every_store_scale_phase_runs_on_the_store_and_owned_paths() {
    for scale in [
        Scale::small(1, false, false),
        Scale::small(2, false, false),
        Scale::small(1, true, false),
        Scale::small(1, false, true),
    ] {
        let bench = Bench::build(scale);
        for phase in Phase::ALL {
            for samples in bench.run(phase, scale.iters) {
                assert_eq!(
                    samples.times.len(),
                    scale.iters,
                    "{} on {} times every iteration",
                    samples.label,
                    scale.path()
                );
            }
        }
    }
}

#[test]
fn the_counting_allocator_counts_this_thread() {
    let (allocations_before, bytes_before) = allocations_on_this_thread();
    let boxed = black_box(vec![0u8; 4096]);
    let (allocations_after, bytes_after) = allocations_on_this_thread();
    drop(boxed);
    assert!(allocations_after > allocations_before);
    assert!(bytes_after - bytes_before >= 4096);
}
