use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use state::persistence::DataDir;
use state::settled::Settled;

use crate::control_scope::{ControlScope, PerScope};
use theme::winter_icon::WinterIconThemeKey;

#[cfg(any(windows, test))]
#[path = "taskbar.rs"]
mod taskbar;

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(windows), path = "linux.rs")]
mod backend;

pub(super) mod api {
    #[cfg(test)]
    pub use super::loaded_by;
    pub use super::{apply_to_windows, current, load, note, saved_by, unfinished_saves};
}

pub fn current() -> &'static str {
    super::checked(saved().as_deref())
}

pub const CHOICE_FILE: &str = "app-icon.json";
const MAX_CHOICE_BYTES: usize = 1024;
const WINDOW_ICON_PIXELS: u32 = 128;
const REFUSED_NOTE: &str = "Ardia can't change its window icon on this desktop yet.";

#[derive(Default)]
struct Store {
    dir: Option<DataDir>,
    loaded: bool,
    id: Option<String>,
    writes: Arc<Writes>,
    applied: Option<WindowIcon>,
    prepared: HashMap<&'static str, Preparation>,
    second_slot: bool,
    refused: bool,
    loads: Arc<Loads>,
}

#[derive(Default)]
struct Loads {
    finished: Mutex<bool>,
    done: Condvar,
}

impl Loads {
    fn finish(&self) {
        *held(&self.finished) = true;
        self.done.notify_all();
    }
}

#[derive(Default)]
struct Writes {
    state: Mutex<WriteState>,
    settled: Condvar,
    #[cfg(test)]
    after_write: Mutex<Option<AfterWrite>>,
}

#[cfg(test)]
type AfterWrite = Box<dyn FnOnce() -> bool + Send>;

#[derive(Default)]
struct WriteState {
    wanted: u64,
    written: u64,
    writing: bool,
    failed: bool,
}

static STORE: PerScope<Store> = PerScope::new();

#[derive(Clone, Debug)]
pub struct PreparedIcon {
    pub image: Arc<image::RgbaImage>,
    pub taskbar: Option<PathBuf>,
    pub taskbar_failed: bool,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn read(dir: &DataDir) -> Option<String> {
    let bytes = dir.read(CHOICE_FILE, MAX_CHOICE_BYTES).ok()??;
    let saved: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    saved.get("icon")?.as_str().map(str::to_owned)
}

pub fn load(dir: Option<PathBuf>, loaded: impl FnOnce(bool) + Send + 'static) {
    let dir = dir.map(DataDir::new);
    let loads = STORE.with(|store| {
        store.dir.clone_from(&dir);
        store.loads = Arc::default();
        Arc::clone(&store.loads)
    });
    let finishes = Arc::clone(&loads);
    let scope = ControlScope::current();
    let started =
        crate::counted::utility_under("ardia-app-icon-load", crate::counted::token(), move || {
            scope.run(|| {
                let id = dir.as_ref().and_then(read);
                let changed = STORE.with(|store| {
                    if store.loaded {
                        return false;
                    }
                    store.loaded = true;
                    let before = super::checked(store.id.as_deref());
                    store.id = id;
                    super::checked(store.id.as_deref()) != before
                });
                loaded(changed);
            });
            finishes.finish();
        });
    if let Err(problem) = started {
        log::warn!("[app-icon] couldn't read the saved app icon: {problem}");
        loads.finish();
    }
}

#[cfg(test)]
pub fn loaded_by(deadline: std::time::Instant) -> bool {
    let loads = STORE.with(|store| Arc::clone(&store.loads));
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    let (finished, _) = loads
        .done
        .wait_timeout_while(held(&loads.finished), left, |finished| !*finished)
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *finished
}

pub fn saved() -> Option<String> {
    STORE.with(|store| store.id.clone())
}

pub fn save(id: &str) -> bool {
    let (dir, writes) = STORE.with(|store| {
        store.loaded = true;
        store.id = Some(id.to_owned());
        (store.dir.clone(), Arc::clone(&store.writes))
    });
    let Some(dir) = dir else {
        return true;
    };
    let starts_writer = {
        let mut state = held(&writes.state);
        state.wanted += 1;
        !std::mem::replace(&mut state.writing, true)
    };
    if starts_writer {
        start_writer(dir, writes);
    }
    true
}

fn start_writer(dir: DataDir, writes: Arc<Writes>) {
    let scope = ControlScope::current();
    let carried = crate::counted::carried();
    let writer = Arc::clone(&writes);
    let started = std::thread::Builder::new()
        .name("ardia-app-icon-save".into())
        .spawn(move || {
            let _counting = carried.enter();
            ::platform::scheduling::ThreadRole::Utility.apply();
            scope.run(|| write_until_settled(&dir, &writer));
        });
    if let Err(problem) = started {
        log::warn!("[app-icon] couldn't save the app icon: {problem}");
        telemetry::counts::count("app_icon_save_failures");
        let mut state = held(&writes.state);
        state.written = state.wanted;
        state.writing = false;
        state.failed = true;
        writes.settled.notify_all();
    }
}

fn write(dir: &DataDir) -> bool {
    saved().is_none_or(|id| {
        let bytes = serde_json::json!({ "icon": id }).to_string();
        dir.write_atomic(CHOICE_FILE, bytes.as_bytes())
            .inspect_err(|problem| {
                log::warn!("[app-icon] couldn't save the app icon: {problem}");
                telemetry::counts::count("app_icon_save_failures");
            })
            .is_ok()
    })
}

fn write_until_settled(dir: &DataDir, writes: &Writes) {
    loop {
        let target = {
            let mut state = held(&writes.state);
            if state.written == state.wanted {
                state.writing = false;
                writes.settled.notify_all();
                return;
            }
            state.wanted
        };
        let written = catch_unwind(AssertUnwindSafe(|| {
            let written = write(dir);
            #[cfg(test)]
            {
                let told = held(&writes.after_write).take();
                if let Some(told) = told {
                    return told();
                }
            }
            written
        }))
        .unwrap_or_else(|_| {
            log::error!("[app-icon] saving the app icon crashed");
            telemetry::counts::count("app_icon_save_failures");
            false
        });
        let mut state = held(&writes.state);
        state.written = target;
        state.failed = !written;
        writes.settled.notify_all();
    }
}

pub fn unfinished_saves() -> impl FnOnce(std::time::Instant) -> Settled + Send + 'static {
    saved_by
}

pub fn saved_by(deadline: std::time::Instant) -> Settled {
    let writes = STORE.with(|store| Arc::clone(&store.writes));
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    let (state, _) = writes
        .settled
        .wait_timeout_while(held(&writes.state), left, |state| {
            state.written != state.wanted
        })
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Settled::of(state.written == state.wanted, !state.failed)
}

#[cfg(test)]
pub fn forget() {
    STORE.with(|store| {
        store.loaded = false;
        store.id = None;
    });
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum WindowIcon {
    Picked(&'static str),
    Tint(WinterIconThemeKey),
}

enum Preparation {
    Pending,
    Complete(WindowIcon, Option<PreparedIcon>),
}

impl WindowIcon {
    fn slot(self) -> &'static str {
        match self {
            Self::Picked(id) => id,
            Self::Tint(_) => "default",
        }
    }

    fn source(self) -> Option<image::RgbaImage> {
        match self {
            Self::Picked(id) => super::variant_source(id),
            Self::Tint(key) => {
                let png = crate::app_icon_theme::themed_icon_png(key, 256)?;
                Some(
                    image::load_from_memory_with_format(&png, image::ImageFormat::Png)
                        .ok()?
                        .to_rgba8(),
                )
            }
        }
    }

    fn file_id(self, second_slot: bool) -> &'static str {
        match self {
            Self::Picked(id) => id,
            Self::Tint(_) if second_slot => "tint-b",
            Self::Tint(_) => "tint-a",
        }
    }
}

fn wanted() -> Option<WindowIcon> {
    let id = super::shown();
    if id != "default" {
        return Some(WindowIcon::Picked(id));
    }
    if !state::platform::PlatformProfile::current()
        .capabilities
        .app_icon_tint()
    {
        return None;
    }
    crate::app_icon_theme::unpack_theme(super::active_theme_bits()).map(WindowIcon::Tint)
}

fn window_icon(source: &image::RgbaImage) -> Arc<image::RgbaImage> {
    Arc::new(super::shrink_premultiplied(source, WINDOW_ICON_PIXELS))
}

#[derive(Debug)]
enum Step {
    Nothing,
    Prepare(WindowIcon),
    Apply(Option<PreparedIcon>),
}

fn next_step(wanted: Option<WindowIcon>) -> Step {
    STORE.with(|store| {
        if store.refused || store.applied == wanted {
            return Step::Nothing;
        }
        let Some(key) = wanted else {
            return Step::Apply(None);
        };
        match store.prepared.get(key.slot()) {
            Some(Preparation::Pending) => Step::Nothing,
            Some(Preparation::Complete(done, icon)) if *done == key => {
                let icon = icon.clone();
                if icon.as_ref().is_none_or(|icon| icon.taskbar_failed)
                    || matches!(key, WindowIcon::Tint(_))
                {
                    store.prepared.remove(key.slot());
                }
                Step::Apply(icon)
            }
            _ => Step::Prepare(key),
        }
    })
}

fn prepare(key: WindowIcon, ready: impl FnOnce() + Send + 'static) {
    let (dir, id) = STORE.with(|store| {
        store.prepared.insert(key.slot(), Preparation::Pending);
        (store.dir.clone(), key.file_id(store.second_slot))
    });
    let scope = ControlScope::current();
    let started = crate::counted::utility_under(
        "ardia-app-icon-prepare",
        crate::counted::token(),
        move || {
            let icon = key
                .source()
                .map(|source| backend::prepare(&source, dir.as_ref(), id));
            if icon.is_none() {
                log::warn!("[app-icon] couldn't prepare the {id} window icon");
            }
            scope.run(|| {
                STORE.with(|store| {
                    store
                        .prepared
                        .insert(key.slot(), Preparation::Complete(key, icon));
                });
                ready();
            });
        },
    );
    if let Err(problem) = started {
        log::warn!("[app-icon] couldn't prepare the {id} window icon: {problem}");
        STORE.with(|store| store.prepared.remove(key.slot()));
    }
}

fn record(shown: Option<WindowIcon>, taken: Option<bool>) -> bool {
    STORE.with(|store| {
        store.applied = shown;
        if matches!(shown, Some(WindowIcon::Tint(_))) {
            store.second_slot = !store.second_slot;
        }
        let refused_now = taken == Some(false) && !store.refused;
        store.refused |= refused_now;
        refused_now
    })
}

pub fn apply_to_windows(cx: &mut gpui::App, again: impl FnOnce() + Send + 'static) {
    let shown = wanted();
    match next_step(shown) {
        Step::Nothing => {}
        Step::Prepare(key) => prepare(key, again),
        Step::Apply(icon) => {
            backend::show_on_taskbar(
                icon.as_ref().and_then(|icon| icon.taskbar.clone()),
                icon.is_some(),
            );
            if record(shown, cx.set_window_icon(icon.map(|icon| icon.image))) {
                telemetry::counts::count("app_icon_window_icon_refusals");
                cx.refresh_windows();
            }
        }
    }
}

#[cfg(test)]
fn hold_prepared(id: &'static str, icon: PreparedIcon) {
    STORE.with(|store| {
        store.prepared.insert(
            id,
            Preparation::Complete(WindowIcon::Picked(id), Some(icon)),
        );
    });
}

pub fn note() -> Option<&'static str> {
    STORE.with(|store| store.refused).then_some(REFUSED_NOTE)
}

pub fn apply(_id: &str, _picked: Option<&str>) {}

pub fn note_launch() {}

pub fn watch_icon_style() {}

pub fn announce(_id: &str) {}

pub fn icon_theme() -> Option<String> {
    None
}

pub fn bundle_icon_name() -> Option<String> {
    None
}

pub fn on_bundle(_shown: &str) -> Option<&'static str> {
    None
}

pub fn claim_dock_tile() -> bool {
    true
}

pub fn clear_engine_dock_tile_view() -> bool {
    false
}

pub fn show(_id: &str, _sliding: impl Fn() -> bool + Clone + Send + 'static) {}

pub fn bundle_icon_png() -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
#[path = "desktop/tests.rs"]
mod tests;
