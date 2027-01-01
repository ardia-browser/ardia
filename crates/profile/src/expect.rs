mod frustration;
pub mod gate;
mod gates;
mod health;
mod kinds;
#[cfg(kani)]
mod proofs;
mod registry;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::fs::{File, remove_file};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use ::fs::durable::{self, new_private_file};
use ::fs::opened_file::{Links, Opened, is_link_error, open as open_file};
use parking_lot::Mutex;
use serde_json::{Map, Value};

pub use frustration::{FRUSTRATION_EVENT, Signal};
pub use gates::{GATE_EVENT, Gate};
pub use health::{
    AppFocus, Handoff, Health, PlatformFocus, PresentPath, Presenting, Renderer, STALL_FLAG_NAMES,
    StalledWith,
};
pub use kinds::{Category, HELD_BUCKETS_MS, Kind, Stage, held_bucket_ms};
pub use registry::{Surface, Token};

use crate::culprit::{IDLE_TRANSACTIONS_STUCK, count_since};
use crate::record::{ENABLED, now_ns};
use crate::trace::flight::{EventKind, Tail, note as record_flight};

pub const STUCK_EVENT: &str = "app_stuck";
const EXIT_MARKER: &str = "profile-exit";
const CARRIED_RETRY_NS: u64 = 5_000_000_000;
const CARRIED_GIVE_UP_NS: u64 = 120_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delivery<'a> {
    Unwired,
    Off,
    On(&'a str),
}

pub(crate) struct Watchdog {
    stall: Option<(u64, Tail)>,
    registry: registry::Registry,
    gates: gates::Gates,
    frustration: frustration::Frustration,
    health: health::Table,
    focused: Option<u64>,
    carried: Option<frustration::Carried>,
    carried_until_ns: u64,
    carried_retry_ns: Option<u64>,
    epoch: Option<String>,
}

impl Watchdog {
    pub(crate) const fn new() -> Self {
        Self {
            stall: None,
            registry: registry::Registry::new(),
            gates: gates::Gates::new(),
            frustration: frustration::Frustration::new(),
            health: health::Table::new(),
            focused: None,
            carried: None,
            carried_until_ns: 0,
            carried_retry_ns: None,
            epoch: None,
        }
    }

    fn follow_consent(&mut self, delivery: Delivery<'_>) -> bool {
        let sharing = match delivery {
            Delivery::Unwired => return false,
            Delivery::Off => None,
            Delivery::On(epoch) => Some(epoch),
        };
        if self.epoch.as_deref() != sharing {
            self.consent_changed();
            self.epoch = sharing.map(str::to_owned);
        }
        sharing.is_some()
    }

    fn carry(&mut self, carried: Option<frustration::Carried>, now_ns: u64) {
        self.carried = carried;
        self.carried_until_ns = now_ns.saturating_add(CARRIED_GIVE_UP_NS);
        self.carried_retry_ns = self.carried.as_ref().map(|_| now_ns);
    }

    fn consent_changed(&mut self) {
        self.registry.consent_changed();
        self.gates.consent_changed();
        self.frustration.consent_changed();
    }

    fn deliver_carried(&mut self, now_ns: u64, delivery: Delivery<'_>) {
        let Some(carried) = self.carried.take() else {
            return;
        };
        self.carried_retry_ns = None;
        match delivery {
            Delivery::On(epoch) if epoch == carried.epoch => {
                for signal in carried.signals.into_iter().flatten() {
                    self.frustration.note(signal, None);
                }
            }
            Delivery::On(_) => {}
            Delivery::Unwired | Delivery::Off if now_ns < self.carried_until_ns => {
                self.carried = Some(carried);
                self.carried_retry_ns = Some(now_ns.saturating_add(CARRIED_RETRY_NS));
            }
            Delivery::Unwired | Delivery::Off => {}
        }
    }

    fn due(&self) -> Option<u64> {
        let pending = self.frustration.has_pending().then_some(0);
        [
            self.registry.next_deadline(),
            self.gates.next_due(),
            pending,
            self.carried_retry_ns,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn note(&mut self, signal: Signal) -> bool {
        let during = self.registry.oldest_live_kind();
        self.frustration.note(signal, during)
    }

    fn expect(&mut self, kind: Kind, surface: Surface, now_ns: u64) -> Option<Token> {
        let began = self.registry.expect(kind, surface, now_ns);
        if kind == Kind::SubmitNavigate && matches!(began, registry::Began::Already(_)) {
            self.note(Signal::EnterRepeat);
        }
        began.token()
    }

    fn window_opened(&mut self, window: u64, category: Category, now_ns: u64) {
        let drawn = self.health.opened(window, category);
        self.frustration.window_opened(window, now_ns);
        if !drawn {
            self.registry
                .expect(Kind::WindowFirstFrame, Surface { category, window }, now_ns);
        }
    }

    fn window_closed(&mut self, window: u64, now_ns: u64) {
        self.registry.window_closed(window);
        self.health.closed(window);
        if self.frustration.window_closed(window, now_ns) {
            self.note(Signal::CloseSoonAfterOpen);
        }
    }

    fn presented(&mut self, window: u64, at_ns: u64) {
        self.health.presented(window, at_ns);
        self.registry
            .fulfil_where(Kind::WindowFirstFrame, |surface| surface.window == window);
    }

    fn follow_focus(&mut self, window: Option<u64>) -> bool {
        self.health.set_focused(window);
        if let Some(window) = window {
            self.registry
                .fulfil_where(Kind::FocusFollow, |surface| surface.window == window);
        }
        std::mem::replace(&mut self.focused, window) != window
    }

    pub(crate) fn drain(
        &mut self,
        now_ns: u64,
        delivery: Delivery<'_>,
    ) -> Vec<(&'static str, Map<String, Value>)> {
        let sharing = self.follow_consent(delivery);
        self.deliver_carried(now_ns, delivery);
        let mut events = Vec::new();
        let health = &self.health;
        self.registry.tick(now_ns, sharing, |stuck| {
            if stuck.reported {
                events.push((STUCK_EVENT, stuck_fields(&stuck, health, now_ns)));
            }
        });
        self.gates
            .tick(now_ns, sharing, |fields| events.push((GATE_EVENT, fields)));
        self.frustration
            .drain(sharing, |fields| events.push((FRUSTRATION_EVENT, fields)));
        events
    }

    fn exit_marker(&mut self, now_ns: u64, now_ms: u64, epoch: Option<&str>) -> Option<String> {
        self.follow_consent(epoch.map_or(Delivery::Off, Delivery::On));
        let epoch = epoch?;
        frustration::exit_marker(now_ms, self.stuck_recently(now_ns), epoch)
    }

    fn stuck_recently(&self, now_ns: u64) -> bool {
        self.registry
            .last_stuck_ns()
            .is_some_and(|at| now_ns.saturating_sub(at) < frustration::QUIT_AFTER_STUCK_NS)
    }
}

fn stuck_fields(
    stuck: &registry::Stuck,
    health: &health::Table,
    now_ns: u64,
) -> Map<String, Value> {
    let snapshot = health.snapshot(stuck.surface.window, now_ns);
    let mut fields = Map::from_iter([
        ("kind".into(), stuck.kind.name().into()),
        ("stage".into(), stuck.stage.name().into()),
        (
            "held_bucket_ms".into(),
            held_bucket_ms(stuck.held_ns).into(),
        ),
        ("window_kind".into(), stuck.surface.category.name().into()),
        ("health_known".into(), snapshot.is_some().into()),
    ]);
    for (name, value) in snapshot.into_iter().flatten() {
        if name != "category" {
            fields.insert(name, value);
        }
    }
    fields
}

static WATCHDOG: Mutex<Watchdog> = Mutex::new(Watchdog::new());
static ACTIVE_SINCE_NS: AtomicU64 = AtomicU64::new(0);
const SETTLED_ACTIVE_NS: u64 = 500_000_000;
static MARKER_PATH: OnceLock<PathBuf> = OnceLock::new();

fn with_watchdog<R>(work: impl FnOnce(&mut Watchdog, u64) -> R) -> R {
    let now = now_ns();
    let mut watchdog = WATCHDOG.lock();
    let before = watchdog.due();
    let result = work(&mut watchdog, now);
    let after = watchdog.due();
    drop(watchdog);
    if after.is_some_and(|due| before.is_none_or(|was| due < was)) {
        crate::wake_reporter();
    }
    result
}

pub fn expect(kind: Kind, surface: Surface) -> Option<Token> {
    if !ENABLED {
        return None;
    }
    with_watchdog(|watchdog, now| watchdog.expect(kind, surface, now))
}

pub fn advance(token: Token, stage: Stage) -> bool {
    ENABLED && WATCHDOG.lock().registry.advance(token, stage)
}

pub fn fulfil(token: Token) -> bool {
    ENABLED && WATCHDOG.lock().registry.fulfil(token)
}

pub fn cancel(token: Token) -> bool {
    ENABLED && WATCHDOG.lock().registry.cancel(token)
}

pub fn fulfil_window(kind: Kind, window: u64) -> usize {
    if !ENABLED {
        return 0;
    }
    WATCHDOG
        .lock()
        .registry
        .fulfil_where(kind, |surface| surface.window == window)
}

pub fn cancel_window(kind: Kind, window: u64) -> usize {
    if !ENABLED {
        return 0;
    }
    WATCHDOG
        .lock()
        .registry
        .cancel_where(kind, |surface| surface.window == window)
}

pub fn advance_window(kind: Kind, window: u64, stage: Stage) -> usize {
    if !ENABLED {
        return 0;
    }
    WATCHDOG
        .lock()
        .registry
        .advance_where(kind, stage, |surface| surface.window == window)
}

pub fn category_of(window: u64) -> Option<Category> {
    WATCHDOG.lock().health.category(window)
}

pub fn window_opened(window: u64, category: Category) {
    if ENABLED && window != 0 {
        record_flight(EventKind::WindowEvent, 1, 0);
        with_watchdog(|watchdog, now| watchdog.window_opened(window, category, now));
    }
}

pub fn window_tracked(window: u64, category: Category) {
    if ENABLED && window != 0 {
        WATCHDOG.lock().health.opened(window, category);
    }
}

pub fn window_closed(window: u64) {
    if ENABLED && window != 0 {
        record_flight(EventKind::WindowEvent, 0, 0);
        with_watchdog(|watchdog, now| watchdog.window_closed(window, now));
    }
}

pub fn ardia_focused(window: Option<u64>) {
    if !ENABLED {
        return;
    }
    let changed = WATCHDOG.lock().follow_focus(window);
    if changed {
        record_flight(EventKind::FocusChange, u16::from(window.is_some()), 0);
    }
}

pub fn update_health(window: u64, change: impl FnOnce(&mut Health)) -> bool {
    if !ENABLED {
        return false;
    }
    let mut watchdog = WATCHDOG.lock();
    let updated = watchdog.health.update(window, change);
    let stuck = watchdog.health.idle_transaction_stuck(window, now_ns());
    drop(watchdog);
    if let Some(since_ns) = stuck {
        count_since(&IDLE_TRANSACTIONS_STUCK, since_ns);
    }
    updated
}

pub fn note(signal: Signal) -> bool {
    ENABLED && with_watchdog(|watchdog, _| watchdog.note(signal))
}

pub(crate) fn app_active_changed(active: bool) {
    if !active {
        ACTIVE_SINCE_NS.store(0, Ordering::Relaxed);
    } else {
        let _ = ACTIVE_SINCE_NS.compare_exchange(0, now_ns(), Ordering::Relaxed, Ordering::Relaxed);
    }
}

pub fn dock_clicked(browser_shown: bool) -> bool {
    let since = ACTIVE_SINCE_NS.load(Ordering::Relaxed);
    let settled = since != 0 && now_ns().saturating_sub(since) >= SETTLED_ACTIVE_NS;
    browser_shown && settled && note(Signal::DockWhileActive)
}

pub fn windows_json() -> Value {
    let now = now_ns();
    let health = WATCHDOG.lock().health.clone();
    let rows = health.all(now);
    Value::Array(rows.into_iter().map(Value::Object).collect())
}

pub fn frame_presented(window: u64, submitted_at: std::time::Instant) {
    if ENABLED && window != 0 {
        WATCHDOG
            .lock()
            .presented(window, crate::record::ns_at(submitted_at));
    }
}

pub(crate) fn due_in_ns(now_ns: u64) -> Option<u64> {
    WATCHDOG.lock().due().map(|due| due.saturating_sub(now_ns))
}

pub(crate) fn drain(
    now_ns: u64,
    delivery: Delivery<'_>,
) -> Vec<(&'static str, Map<String, Value>)> {
    let total = crate::hang_total();
    let changed = total > 0
        && WATCHDOG
            .lock()
            .stall
            .as_ref()
            .is_none_or(|(seen, _)| *seen != total);
    let tail = if changed {
        crate::recent_hangs()
            .first()
            .map(|hang| Tail::capture(hang.at_ns))
    } else {
        None
    };
    let mut watchdog = WATCHDOG.lock();
    if let Some(tail) = tail {
        watchdog.stall = Some((total, tail));
    }
    watchdog.drain(now_ns, delivery)
}

pub(crate) fn before_stall(at_ns: u64) -> Tail {
    WATCHDOG
        .try_lock()
        .and_then(|watchdog| watchdog.stall.filter(|(_, tail)| tail.until_ns == at_ns))
        .map_or_else(|| Tail::capture(at_ns), |(_, tail)| tail)
}

enum MarkerRead {
    Missing,
    Transient(std::io::Error),
    Rejected,
    Bytes(Vec<u8>),
}

fn read_marker_stream(mut reader: impl Read, capacity: usize, limit: u64) -> MarkerRead {
    let mut bytes = Vec::with_capacity(capacity);
    match reader
        .by_ref()
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
    {
        Ok(_) if bytes.len() as u64 <= limit => MarkerRead::Bytes(bytes),
        Ok(_) => MarkerRead::Rejected,
        Err(problem) => MarkerRead::Transient(problem),
    }
}

fn read_marker_opened(opened: Opened, limit: u64) -> MarkerRead {
    let (file, meta) = match opened {
        Opened::Missing => return MarkerRead::Missing,
        Opened::Failed(problem) if is_link_error(&problem) => return MarkerRead::Rejected,
        Opened::Failed(problem) => return MarkerRead::Transient(problem),
        Opened::File(file, meta) => (file, meta),
    };
    if !meta.is_file() || meta.len() > limit {
        drop(file);
        return MarkerRead::Rejected;
    }
    let capacity = usize::try_from(meta.len()).unwrap_or(0);
    read_marker_stream(file, capacity, limit)
}

fn read_exit_marker_with(
    path: &Path,
    now_ms: u64,
    read: impl FnOnce(&Path) -> MarkerRead,
    remove: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Option<frustration::Carried> {
    let bytes = match read(path) {
        MarkerRead::Missing => return None,
        MarkerRead::Transient(problem) => {
            log::debug!("the exit marker wasn't read: {problem}");
            return None;
        }
        MarkerRead::Rejected => None,
        MarkerRead::Bytes(bytes) => Some(bytes),
    };
    let removed = match remove(path) {
        Ok(()) => true,
        Err(problem) => {
            log::debug!(
                "the exit marker at {} wasn't removed: {problem}",
                path.display()
            );
            false
        }
    };
    let bytes = bytes.filter(|_| removed)?;
    let marker = std::str::from_utf8(&bytes).ok()?;
    frustration::read_exit_marker(marker, now_ms)
}

fn read_exit_marker_with_remove(
    path: &Path,
    now_ms: u64,
    remove: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Option<frustration::Carried> {
    read_exit_marker_with(
        path,
        now_ms,
        |path| {
            read_marker_opened(
                open_file(path, Links::Refuse),
                frustration::MAX_EXIT_MARKER_BYTES as u64,
            )
        },
        remove,
    )
}

fn read_exit_marker_file(path: &Path, now_ms: u64) -> Option<frustration::Carried> {
    read_exit_marker_with_remove(path, now_ms, |path| remove_file(path))
}

#[derive(Debug)]
struct MarkerWriteError {
    cause: std::io::Error,
    leftover: Option<(PathBuf, std::io::Error)>,
}

impl std::fmt::Display for MarkerWriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.cause)?;
        if let Some((path, cleanup)) = &self.leftover {
            write!(
                f,
                "; staged file {} could not be removed: {cleanup}",
                path.display()
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for MarkerWriteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

static STAGED_MARKER_SEQ: AtomicU64 = AtomicU64::new(0);

fn staged_marker_path(path: &Path) -> std::io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the exit marker path names no file",
        )
    })?;
    let mut staged = OsString::from(".");
    staged.push(name);
    staged.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        STAGED_MARKER_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(path.with_file_name(staged))
}

fn create_staged_marker(path: &Path) -> std::io::Result<(PathBuf, File)> {
    let mut last_error = None;
    for _ in 0..8 {
        let staged_path = staged_marker_path(path)?;
        match new_private_file(&staged_path) {
            Ok(file) => return Ok((staged_path, file)),
            Err(problem) if problem.kind() == std::io::ErrorKind::AlreadyExists => {
                last_error = Some(problem);
            }
            Err(problem) => return Err(problem),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not allocate a staged exit marker path",
        )
    }))
}

fn rollback_staged(
    staged_path: PathBuf,
    cause: std::io::Error,
    remove: impl FnOnce(&Path) -> std::io::Result<()>,
) -> MarkerWriteError {
    let leftover = match remove(&staged_path) {
        Ok(()) => None,
        Err(cleanup) => Some((staged_path, cleanup)),
    };
    MarkerWriteError { cause, leftover }
}

fn write_exit_marker_with(
    path: &Path,
    marker: &str,
    write: impl FnOnce(&mut File, &[u8]) -> std::io::Result<()>,
    publish: impl FnOnce(File, &Path, &Path) -> std::io::Result<()>,
    remove: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), MarkerWriteError> {
    let (staged_path, mut file) = create_staged_marker(path).map_err(|cause| MarkerWriteError {
        cause,
        leftover: None,
    })?;
    if let Err(cause) = write(&mut file, marker.as_bytes()) {
        drop(file);
        return Err(rollback_staged(staged_path, cause, remove));
    }
    if let Err(cause) = publish(file, &staged_path, path) {
        return Err(rollback_staged(staged_path, cause, remove));
    }
    Ok(())
}

fn write_exit_marker_file(path: &Path, marker: &str) -> Result<(), MarkerWriteError> {
    write_exit_marker_with(
        path,
        marker,
        |file, bytes| file.write_all(bytes),
        |file, staged_path, target| durable::rename(file, staged_path, target).map(|_| ()),
        |path| remove_file(path),
    )
}

pub(crate) fn launched(data_dir: &Path, now_ms: u64) {
    let path = data_dir.join(EXIT_MARKER);
    if let Some(carried) = read_exit_marker_file(&path, now_ms) {
        with_watchdog(|watchdog, now| watchdog.carry(Some(carried), now));
    }
    let _ = MARKER_PATH.set(path);
}

pub(crate) fn quitting(now_ms: u64, epoch: Option<&str>) {
    let Some(path) = MARKER_PATH.get() else {
        return;
    };
    let Some(marker) = WATCHDOG.lock().exit_marker(now_ns(), now_ms, epoch) else {
        return;
    };
    if let Err(problem) = write_exit_marker_file(path, &marker) {
        if problem.leftover.is_some() {
            log::warn!("the exit marker wasn't written: {problem}");
        } else {
            log::debug!("the exit marker wasn't written: {problem}");
        }
    }
}

#[cfg(test)]
pub(crate) fn reset_for_tests() {
    *WATCHDOG.lock() = Watchdog::new();
    ACTIVE_SINCE_NS.store(0, Ordering::Relaxed);
}
