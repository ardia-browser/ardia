use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use super::{MemoryPressure, SystemState, available_memory_pressure};

const POWER_SUPPLY_ROOT: &str = "/sys/class/power_supply";
const PLATFORM_PROFILE: &str = "/sys/firmware/acpi/platform_profile";
const MEMINFO: &str = "/proc/meminfo";
const OWN_CGROUP: &str = "/proc/self/cgroup";
const CGROUP_MOUNT: &str = "/sys/fs/cgroup";
const SYSTEM_MEMORY_PRESSURE: &str = "/proc/pressure/memory";
const PROC_MAGIC: i64 = 0x9fa0;
const CGROUP2_MAGIC: i64 = 0x6367_7270;
const PSI_TRIGGER: &[u8] = b"some 150000 2000000\0";
const SHORTEST_WINDOW_US: u64 = 500_000;
const MEASURE_WAIT_MS: i32 = 1_000;
const ELEVATED_WAIT_MS: i32 = 30_000;
const POLLED_WAIT_MS: i32 = 30_000;
const ARMED_WAIT_MS: i32 = 60_000;
const UEVENT_COALESCE: Duration = Duration::from_millis(200);
const UEVENT_DRAIN_MAX: usize = 256;
const UEVENT_GROUP_KERNEL: u32 = 1;
const NO_PSI: u8 = u8::MAX;

static PSI_LEVEL: AtomicU8 = AtomicU8::new(NO_PSI);

pub(crate) fn kib_bytes(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let value = line.strip_prefix(name)?.strip_prefix(':')?.trim();
        let kib: u64 = value.strip_suffix("kB")?.trim_end().parse().ok()?;
        kib.checked_mul(1024)
    })
}

fn attribute(dir: &Path, name: &str) -> Option<String> {
    crate::posix::read_lossy(dir.join(name)).map(|text| text.trim().to_owned())
}

fn number(dir: &Path, name: &str) -> Option<u64> {
    attribute(dir, name)?.parse().ok()
}

#[derive(Clone, Copy, PartialEq)]
enum ChargeUnit {
    Energy,
    Charge,
    Percent,
}

fn battery_charge(dir: &Path) -> Option<(ChargeUnit, u64, u64)> {
    for (unit, now, full) in [
        (ChargeUnit::Energy, "energy_now", "energy_full"),
        (ChargeUnit::Charge, "charge_now", "charge_full"),
    ] {
        if let (Some(now), Some(full)) = (number(dir, now), number(dir, full))
            && full > 0
        {
            return Some((unit, now.min(full), full));
        }
    }
    number(dir, "capacity").map(|percent| (ChargeUnit::Percent, percent.min(100), 100))
}

fn battery_level(charges: &[(ChargeUnit, u64, u64)]) -> Option<f64> {
    let &(first, _, _) = charges.first()?;
    if charges.iter().all(|&(unit, _, _)| unit == first) {
        let now: u128 = charges.iter().map(|&(_, now, _)| u128::from(now)).sum();
        let full: u128 = charges.iter().map(|&(_, _, full)| u128::from(full)).sum();
        return Some(now as f64 / full as f64);
    }
    let sum: f64 = charges
        .iter()
        .map(|&(_, now, full)| now as f64 / full as f64)
        .sum();
    Some(sum / charges.len() as f64)
}

pub(super) fn power_state(root: &Path) -> (bool, Option<f64>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return (false, None);
    };
    let mut mains_online = false;
    let mut mains_known = false;
    let mut external_online = false;
    let mut batteries = 0usize;
    let mut discharging = false;
    let mut charges = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let scope = attribute(&dir, "scope");
        if scope.as_deref() == Some("Device") {
            continue;
        }
        match attribute(&dir, "type").as_deref() {
            Some("Mains") => {
                if let Some(online) = number(&dir, "online") {
                    mains_online |= online != 0;
                    mains_known = true;
                }
            }
            Some("Battery") if attribute(&dir, "present").as_deref() != Some("0") => {
                batteries += 1;
                discharging |= attribute(&dir, "status").as_deref() == Some("Discharging");
                charges.extend(battery_charge(&dir));
            }
            Some(_) if scope.as_deref() == Some("System") => {
                if let Some(online) = number(&dir, "online") {
                    external_online |= online != 0;
                }
            }
            _ => {}
        }
    }
    if batteries == 0 {
        return (false, None);
    }
    let plugged = mains_online || (external_online && !discharging);
    let on_battery = !plugged && (discharging || mains_known);
    (on_battery, battery_level(&charges))
}

pub(super) fn low_power_profile(profile: &str) -> bool {
    matches!(profile.trim(), "low-power" | "power-saver")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PsiTotals {
    some: u64,
    some_avg10: f64,
    full: Option<u64>,
    full_avg10: Option<f64>,
}

pub(super) fn parse_psi(text: &str) -> Option<PsiTotals> {
    let mut totals: Option<PsiTotals> = None;
    for line in text.lines() {
        let (some, rest) = match line.split_once(' ') {
            Some(("some", rest)) => (true, rest),
            Some(("full", rest)) => (false, rest),
            _ => continue,
        };
        let field = |name: &str| {
            rest.split(' ')
                .find_map(|token| token.strip_prefix(name)?.strip_prefix('='))
        };
        let average = field("avg10")?
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && (0.0..=100.0).contains(value))?;
        let total: u64 = field("total")?.parse().ok()?;
        if some {
            let entry = totals.get_or_insert(PsiTotals {
                some: total,
                some_avg10: average,
                full: None,
                full_avg10: None,
            });
            entry.some = total;
            entry.some_avg10 = average;
        } else {
            let entry = totals.as_mut()?;
            entry.full = Some(total);
            entry.full_avg10 = Some(average);
        }
    }
    totals
}

fn classify(some: f64, full: f64, current: MemoryPressure) -> MemoryPressure {
    let holds_critical = current == MemoryPressure::Critical && (full >= 0.05 || some >= 0.20);
    if full >= 0.10 || some >= 0.40 || holds_critical {
        MemoryPressure::Critical
    } else if some >= 0.10 || (current != MemoryPressure::Normal && some >= 0.05) {
        MemoryPressure::Warning
    } else {
        MemoryPressure::Normal
    }
}

fn worse(left: MemoryPressure, right: MemoryPressure) -> MemoryPressure {
    if right.severity() > left.severity() {
        right
    } else {
        left
    }
}

fn from_severity(severity: u8) -> MemoryPressure {
    match severity {
        0 => MemoryPressure::Normal,
        1 => MemoryPressure::Warning,
        _ => MemoryPressure::Critical,
    }
}

fn classify_averages(totals: PsiTotals, current: MemoryPressure) -> MemoryPressure {
    classify(
        totals.some_avg10 / 100.0,
        totals.full_avg10.unwrap_or(0.0) / 100.0,
        current,
    )
}

#[derive(Debug, Default)]
pub(super) struct PsiTracker {
    level: MemoryPressure,
    baseline: Option<(PsiTotals, u64)>,
    measuring: bool,
}

impl PsiTracker {
    pub(super) fn observe(
        &mut self,
        totals: PsiTotals,
        now_us: u64,
        triggered: bool,
    ) -> MemoryPressure {
        if triggered {
            self.level = worse(self.level, MemoryPressure::Warning);
            self.baseline = Some((totals, now_us));
            self.measuring = true;
            return self.level;
        }
        let Some((base, base_us)) = self.baseline else {
            self.level = classify_averages(totals, self.level);
            self.baseline = Some((totals, now_us));
            return self.level;
        };
        let full_went_back =
            matches!((totals.full, base.full), (Some(now), Some(then)) if now < then);
        if totals.some < base.some || full_went_back || now_us < base_us {
            self.baseline = Some((totals, now_us));
            self.measuring = false;
            return self.level;
        }
        let window = now_us - base_us;
        if window < SHORTEST_WINDOW_US {
            return self.level;
        }
        let stall = |now: u64, then: u64| (now - then) as f64 / window as f64;
        let full = match (totals.full, base.full) {
            (Some(now), Some(then)) => stall(now, then),
            _ => 0.0,
        };
        self.level = classify(stall(totals.some, base.some), full, self.level);
        self.baseline = Some((totals, now_us));
        self.measuring = false;
        self.level
    }

    fn wait_ms(&self, armed: bool) -> i32 {
        if self.measuring {
            MEASURE_WAIT_MS
        } else if self.level != MemoryPressure::Normal {
            ELEVATED_WAIT_MS
        } else if armed {
            ARMED_WAIT_MS
        } else {
            POLLED_WAIT_MS
        }
    }
}

pub(super) fn own_cgroup(proc_self_cgroup: &str) -> Option<&str> {
    let path = proc_self_cgroup
        .lines()
        .find_map(|line| line.strip_prefix("0::"))?;
    (path.starts_with('/') && !path.split('/').any(|part| part == "." || part == ".."))
        .then_some(path)
}

pub(super) fn pressure_files(proc_self_cgroup: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(cgroup) = own_cgroup(proc_self_cgroup).filter(|path| *path != "/") {
        files.push(PathBuf::from(format!(
            "{CGROUP_MOUNT}{cgroup}/memory.pressure"
        )));
    }
    files.push(PathBuf::from(SYSTEM_MEMORY_PRESSURE));
    files
}

fn own_pressure_files() -> Vec<PathBuf> {
    pressure_files(&crate::posix::read_lossy(OWN_CGROUP).unwrap_or_default())
}

fn read_at_start(file: &File, buffer: &mut [u8]) -> Option<usize> {
    loop {
        match file.read_at(buffer, 0) {
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            result => return result.ok(),
        }
    }
}

fn read_psi(file: &File) -> Option<PsiTotals> {
    let mut buffer = [0u8; 512];
    let length = read_at_start(file, &mut buffer)?;
    parse_psi(&String::from_utf8_lossy(&buffer[..length]))
}

fn pressure_filesystem(file: &File) -> bool {
    let mut info: libc::statfs = unsafe { std::mem::zeroed() };
    let read = unsafe { libc::fstatfs(file.as_raw_fd(), &raw mut info) } == 0;
    read && matches!(info.f_type as i64, PROC_MAGIC | CGROUP2_MAGIC)
}

fn arm(mut file: &File) -> bool {
    loop {
        match file.write(PSI_TRIGGER) {
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            result => return result.is_ok_and(|written| written == PSI_TRIGGER.len()),
        }
    }
}

struct PsiSource {
    file: File,
    armed: bool,
    triggered: bool,
    tracker: PsiTracker,
}

fn open_psi(path: &Path) -> Option<PsiSource> {
    let source = |file, armed| PsiSource {
        file,
        armed,
        triggered: false,
        tracker: PsiTracker::default(),
    };
    if let Ok(file) = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        && pressure_filesystem(&file)
        && read_psi(&file).is_some()
        && arm(&file)
    {
        return Some(source(file, true));
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    read_psi(&file)?;
    Some(source(file, false))
}

fn sampled_psi_pressure() -> Option<MemoryPressure> {
    own_pressure_files()
        .iter()
        .filter_map(|path| parse_psi(&crate::posix::read_lossy(path)?))
        .map(|totals| classify_averages(totals, MemoryPressure::Normal))
        .reduce(worse)
}

fn psi_pressure() -> Option<MemoryPressure> {
    match PSI_LEVEL.load(Ordering::Acquire) {
        NO_PSI => sampled_psi_pressure(),
        severity => Some(from_severity(severity)),
    }
}

pub(super) fn meminfo(text: &str) -> (u64, Option<u64>) {
    (
        kib_bytes(text, "MemTotal").unwrap_or(0),
        kib_bytes(text, "MemAvailable"),
    )
}

pub fn read() -> SystemState {
    let (on_battery, battery_level) = power_state(Path::new(POWER_SUPPLY_ROOT));
    let (physical_memory, available) =
        crate::posix::read_lossy(MEMINFO).map_or((0, None), |text| meminfo(&text));
    let memory_pressure = psi_pressure().unwrap_or_else(|| {
        available.map_or(MemoryPressure::Normal, |available| {
            available_memory_pressure(physical_memory, available, false)
        })
    });
    SystemState {
        on_battery,
        battery_level,
        low_power_mode: crate::posix::read_lossy(PLATFORM_PROFILE)
            .is_some_and(|profile| low_power_profile(&profile)),
        memory_pressure,
        physical_memory,
    }
}

pub(super) fn is_power_supply_uevent(message: &[u8]) -> bool {
    message
        .split(|byte| *byte == 0)
        .any(|field| field == b"SUBSYSTEM=power_supply")
}

fn uevent_socket() -> Option<OwnedFd> {
    let fd = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_DGRAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            libc::NETLINK_KOBJECT_UEVENT,
        )
    };
    if fd < 0 {
        return None;
    }
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    address.nl_groups = UEVENT_GROUP_KERNEL;
    let bound = unsafe {
        libc::bind(
            socket.as_raw_fd(),
            (&raw const address).cast(),
            std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    } == 0;
    bound.then_some(socket)
}

fn drain_uevents(socket: &OwnedFd, poll_err: bool) -> (bool, bool) {
    let mut buffer = [0u8; 8192];
    let mut power = false;
    let mut saw_enobufs = false;
    let mut received_any = false;
    let mut fatal_err = false;
    for _ in 0..UEVENT_DRAIN_MAX {
        let length = unsafe {
            libc::recv(
                socket.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                libc::MSG_DONTWAIT,
            )
        };
        if let Ok(length) = usize::try_from(length) {
            received_any = true;
            power |= is_power_supply_uevent(&buffer[..length]);
            continue;
        }
        let error = std::io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINTR) => {}
            Some(libc::ENOBUFS) => {
                power = true;
                saw_enobufs = true;
            }
            _ if error.kind() == std::io::ErrorKind::WouldBlock => break,
            _ => {
                fatal_err = true;
                break;
            }
        }
    }
    let keep = !fatal_err && (!poll_err || saw_enobufs || received_any);
    (power, keep)
}

fn open_profile() -> Option<File> {
    let file = File::open(PLATFORM_PROFILE).ok()?;
    read_at_start(&file, &mut [0u8; 64])?;
    Some(file)
}

fn remaining_timeout_ms(deadline: Instant, now: Instant) -> i32 {
    let left = deadline.saturating_duration_since(now);
    let ceil_ms = left.as_millis() + u128::from(!left.subsec_nanos().is_multiple_of(1_000_000));
    ceil_ms.min(i32::MAX as u128) as i32
}

fn poll_ready(fds: &mut [libc::pollfd], deadline: Instant) -> libc::c_int {
    loop {
        let timeout_ms = remaining_timeout_ms(deadline, Instant::now());
        if timeout_ms == 0 {
            return 0;
        }
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) };
        if ready >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
            return ready;
        }
    }
}

struct Watcher {
    uevents: Option<OwnedFd>,
    profile: Option<File>,
    psi: Vec<PsiSource>,
    started: Instant,
}

impl Watcher {
    fn run(mut self) {
        loop {
            self.sample_psi();
            if let Some(hub) = super::WATCH_HUB.get() {
                hub.refresh();
            }
            let deadline = Instant::now() + Duration::from_millis(self.next_timeout_ms());
            self.wait_for_cycle(deadline);
        }
    }

    fn wait_for_cycle(&mut self, deadline: Instant) {
        while !self.wait_until(deadline) {}
    }

    fn next_timeout_ms(&self) -> u64 {
        let timeout_ms = self
            .psi
            .iter()
            .map(|source| source.tracker.wait_ms(source.armed))
            .min()
            .unwrap_or(POLLED_WAIT_MS);
        u64::try_from(timeout_ms).unwrap_or(POLLED_WAIT_MS as u64)
    }

    fn sample_psi(&mut self) {
        let now_us = u64::try_from(self.started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let mut level = MemoryPressure::Normal;
        self.psi.retain_mut(|source| {
            let Some(totals) = read_psi(&source.file) else {
                return false;
            };
            let triggered = std::mem::take(&mut source.triggered);
            level = worse(level, source.tracker.observe(totals, now_us, triggered));
            true
        });
        let severity = if self.psi.is_empty() {
            NO_PSI
        } else {
            level.severity()
        };
        PSI_LEVEL.store(severity, Ordering::Release);
    }

    fn wait_until(&mut self, deadline: Instant) -> bool {
        let watch = |fd: i32, events: i16| libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        let mut fds = Vec::new();
        let uevent_at = self.uevents.as_ref().map(|socket| {
            fds.push(watch(socket.as_raw_fd(), libc::POLLIN));
            fds.len() - 1
        });
        let profile_at = self.profile.as_ref().map(|profile| {
            fds.push(watch(profile.as_raw_fd(), libc::POLLPRI));
            fds.len() - 1
        });
        let psi_from = fds.len();
        let armed: Vec<usize> = (0..self.psi.len())
            .filter(|index| self.psi[*index].armed)
            .collect();
        fds.extend(
            armed
                .iter()
                .map(|index| watch(self.psi[*index].file.as_raw_fd(), libc::POLLPRI)),
        );
        if fds.is_empty() {
            let sleep_for = deadline.saturating_duration_since(Instant::now());
            if !sleep_for.is_zero() {
                std::thread::sleep(sleep_for);
            }
            return true;
        }
        let ready = poll_ready(&mut fds, deadline);
        if ready < 0 {
            let sleep_for = deadline.saturating_duration_since(Instant::now());
            if !sleep_for.is_zero() {
                std::thread::sleep(sleep_for);
            }
            return true;
        }
        if ready == 0 {
            return true;
        }
        let mut changed = false;
        let broken = libc::POLLERR | libc::POLLHUP | libc::POLLNVAL;
        for (offset, index) in armed.into_iter().enumerate() {
            let revents = fds[psi_from + offset].revents;
            let source = &mut self.psi[index];
            if revents & broken != 0 {
                source.armed = false;
                changed = true;
            } else if revents & libc::POLLPRI != 0 {
                source.triggered = true;
                changed = true;
            }
        }
        if let Some(at) = profile_at
            && fds[at].revents != 0
        {
            changed = true;
            let rearmed = fds[at].revents & libc::POLLNVAL == 0
                && self
                    .profile
                    .as_ref()
                    .is_some_and(|profile| read_at_start(profile, &mut [0u8; 64]).is_some());
            if !rearmed {
                self.profile = None;
            }
        }
        if let Some(at) = uevent_at
            && fds[at].revents != 0
        {
            changed |= self.handle_uevent_revents(fds[at].revents, deadline);
        }
        changed || Instant::now() >= deadline
    }

    fn handle_uevent_revents(&mut self, revents: i16, deadline: Instant) -> bool {
        if revents & (libc::POLLHUP | libc::POLLNVAL) != 0 {
            let power = if revents & libc::POLLNVAL == 0 {
                self.uevents
                    .as_ref()
                    .is_some_and(|socket| drain_uevents(socket, false).0)
            } else {
                false
            };
            self.uevents = None;
            return power;
        }
        let Some(socket) = self.uevents.as_ref() else {
            return false;
        };
        let poll_err = revents & libc::POLLERR != 0;
        if !poll_err {
            let coalesce = UEVENT_COALESCE.min(deadline.saturating_duration_since(Instant::now()));
            if !coalesce.is_zero() {
                std::thread::sleep(coalesce);
            }
        }
        let (power, keep) = drain_uevents(socket, poll_err);
        if !keep {
            self.uevents = None;
        }
        power
    }
}

pub fn start_notifications() -> bool {
    let Some(uevents) = uevent_socket() else {
        return false;
    };
    let watcher = Watcher {
        uevents: Some(uevents),
        profile: open_profile(),
        psi: own_pressure_files()
            .iter()
            .filter_map(|path| open_psi(path))
            .collect(),
        started: Instant::now(),
    };
    std::thread::Builder::new()
        .name("ardia-sys-state".into())
        .spawn(move || watcher.run())
        .is_ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    use super::super::WatchHub;
    use super::*;

    fn supply(root: &Path, name: &str, attributes: &[(&str, &str)]) {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).expect("supply dir");
        for (key, value) in attributes {
            std::fs::write(dir.join(key), format!("{value}\n")).expect("supply attribute");
        }
    }

    #[test]
    fn power_supplies_decide_unplugged_and_charge() {
        let root = tempfile::tempdir().expect("tempdir");
        let root = root.path();
        assert_eq!(power_state(&root.join("missing")), (false, None));
        supply(
            root,
            "hidpp_battery_0",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("status", "Discharging"),
                ("capacity", "40"),
            ],
        );
        supply(root, "AC", &[("type", "Mains"), ("online", "0")]);
        assert_eq!(power_state(root), (false, None));
        supply(
            root,
            "BAT0",
            &[
                ("type", "Battery"),
                ("status", "Discharging"),
                ("energy_now", "30000000"),
                ("energy_full", "40000000"),
            ],
        );
        assert_eq!(power_state(root), (true, Some(0.75)));
        supply(
            root,
            "BAT1",
            &[
                ("type", "Battery"),
                ("scope", "System"),
                ("status", "Not charging"),
                ("energy_now", "0"),
                ("energy_full", "20000000"),
            ],
        );
        assert_eq!(power_state(root), (true, Some(0.5)));
        supply(root, "BAT1", &[("present", "0")]);
        assert_eq!(power_state(root), (true, Some(0.75)));
        supply(root, "AC", &[("online", "1")]);
        supply(root, "BAT0", &[("status", "Charging")]);
        assert_eq!(power_state(root), (false, Some(0.75)));
    }

    #[test]
    fn batteries_without_mains_follow_their_status_and_mixed_units() {
        let root = tempfile::tempdir().expect("tempdir");
        let root = root.path();
        supply(
            root,
            "BAT0",
            &[
                ("type", "Battery"),
                ("status", "Full"),
                ("charge_now", "5000000"),
                ("charge_full", "4000000"),
            ],
        );
        supply(root, "BAT1", &[("type", "Battery"), ("capacity", "250")]);
        assert_eq!(power_state(root), (false, Some(1.0)));
        supply(
            root,
            "BAT1",
            &[("capacity", "0"), ("status", "Discharging")],
        );
        assert_eq!(power_state(root), (true, Some(0.5)));
        supply(
            root,
            "ucsi-source-psy-USBC000:001",
            &[("type", "USB"), ("online", "1")],
        );
        assert_eq!(power_state(root), (true, Some(0.5)));
        supply(root, "ucsi-source-psy-USBC000:001", &[("online", "0")]);
        supply(root, "BAT1", &[("status", "Full")]);
        assert_eq!(power_state(root), (false, Some(0.5)));
    }

    #[test]
    fn system_scoped_usbc_charger_overrides_offline_mains_and_replugs_cleanly() {
        let root = tempfile::tempdir().expect("tempdir");
        let r = root.path();
        let (u1, u2) = ("ucsi-source-psy-USBC000:001", "ucsi-source-psy-USBC000:002");
        supply(r, "AC0", &[("type", "Mains"), ("online", "0")]);
        supply(
            r,
            "BAT0",
            &[
                ("type", "Battery"),
                ("status", "Charging"),
                ("capacity", "42"),
            ],
        );
        supply(
            r,
            u1,
            &[("type", "USB"), ("scope", "System"), ("online", "1")],
        );
        supply(
            r,
            u2,
            &[("type", "USB"), ("scope", "System"), ("online", "0")],
        );
        assert_eq!(power_state(r), (false, Some(0.42)));
        supply(r, u1, &[("online", "0")]);
        supply(r, u2, &[("online", "1")]);
        assert_eq!(power_state(r), (false, Some(0.42)));
        supply(r, "BAT0", &[("status", "Discharging")]);
        assert_eq!(power_state(r), (true, Some(0.42)));
        supply(r, u2, &[("online", "0")]);
        supply(r, "BAT0", &[("status", "Not charging")]);
        assert_eq!(power_state(r), (true, Some(0.42)));
    }

    #[test]
    fn remaining_timeout_and_unrelated_events_honor_deadline() {
        let ms = Duration::from_millis;
        let start = Instant::now();
        let dl = start + ms(250);
        assert_eq!(remaining_timeout_ms(dl, start), 250);
        assert_eq!(remaining_timeout_ms(dl, start + ms(249)), 1);
        assert_eq!(remaining_timeout_ms(dl, dl - Duration::from_micros(200)), 1);
        assert_eq!(remaining_timeout_ms(dl, dl), 0);
        assert_eq!(remaining_timeout_ms(dl, dl + ms(10)), 0);

        let mut pair = [0i32; 2];
        let kind = libc::SOCK_DGRAM | libc::SOCK_NONBLOCK;
        assert_eq!(
            unsafe { libc::socketpair(libc::AF_UNIX, kind, 0, pair.as_mut_ptr()) },
            0
        );
        let (rfd, wfd) = unsafe { (OwnedFd::from_raw_fd(pair[0]), OwnedFd::from_raw_fd(pair[1])) };
        let mut w = Watcher {
            uevents: Some(rfd),
            profile: None,
            psi: Vec::new(),
            started: start,
        };
        let end = Instant::now() + ms(60);
        let send = |data: &[u8]| unsafe {
            libc::send(wfd.as_raw_fd(), data.as_ptr().cast(), data.len(), 0)
        };
        let usb = b"change@/devices/pci\0SUBSYSTEM=usb\0";
        assert_eq!(send(usb), usb.len() as isize);
        w.wait_for_cycle(end);
        let done = Instant::now();
        assert!(done + ms(5) >= end && done < end + ms(120));

        assert_eq!(send(usb), usb.len() as isize);
        assert!(!w.handle_uevent_revents(libc::POLLERR | libc::POLLIN, Instant::now() + ms(500)));
        assert!(w.uevents.is_some());
        let pwr = b"change@/devices/AC0\0SUBSYSTEM=power_supply\0";
        assert_eq!(send(pwr), pwr.len() as isize);
        assert!(w.wait_until(Instant::now() + ms(500)));
        assert!(w.uevents.is_some());
        assert!(!w.handle_uevent_revents(libc::POLLERR, Instant::now() + ms(500)));
        assert!(w.uevents.is_none());
    }

    #[test]
    fn only_low_power_profiles_count() {
        assert!(low_power_profile("low-power\n"));
        assert!(low_power_profile("power-saver"));
        assert!(!low_power_profile("balanced\n"));
        assert!(!low_power_profile(""));
    }

    #[test]
    fn meminfo_reads_total_and_available_bytes() {
        let text = "MemTotal:       16318268 kB\nMemFree:  100 kB\nMemAvailable:    8159134 kB\n";
        assert_eq!(meminfo(text), (16_318_268 * 1024, Some(8_159_134 * 1024)));
        assert_eq!(meminfo("MemTotal: 2048 kB\n"), (2 << 20, None));
        assert_eq!(
            meminfo("MemTotal: lots kB\nMemAvailableX: 1 kB\n"),
            (0, None)
        );
    }

    fn totals(some: u64, some_avg10: f64, full: u64) -> PsiTotals {
        PsiTotals {
            some,
            some_avg10,
            full: Some(full),
            full_avg10: Some(0.0),
        }
    }

    #[test]
    fn psi_parses_some_and_full_and_rejects_garbage() {
        let text = concat!(
            "some avg10=12.50 avg60=1.00 avg300=0.00 total=900\n",
            "full avg10=0.00 avg60=0.00 avg300=0.00 total=40\n"
        );
        assert_eq!(parse_psi(text), Some(totals(900, 12.5, 40)));
        assert_eq!(
            parse_psi("some avg10=0.00 avg60=0.00 avg300=0.00 total=7\n").map(|psi| psi.full),
            Some(None)
        );
        assert_eq!(
            parse_psi("full avg10=0.00 avg60=0.00 avg300=0.00 total=7\n"),
            None
        );
        assert_eq!(
            parse_psi("some avg10=NaN avg60=0.00 avg300=0.00 total=7\n"),
            None
        );
        assert_eq!(parse_psi("some avg10=1.00 total=-1\n"), None);
        assert_eq!(parse_psi(""), None);
    }

    #[test]
    fn psi_tracker_classifies_stall_with_hysteresis() {
        let mut tracker = PsiTracker::default();
        assert_eq!(
            tracker.observe(totals(0, 45.0, 0), 0, false),
            MemoryPressure::Critical
        );
        tracker = PsiTracker::default();
        assert_eq!(
            tracker.observe(totals(0, 0.0, 0), 0, false),
            MemoryPressure::Normal
        );
        assert_eq!(tracker.wait_ms(true), ARMED_WAIT_MS);
        assert_eq!(tracker.wait_ms(false), POLLED_WAIT_MS);
        assert_eq!(
            tracker.observe(totals(0, 0.0, 0), 1_000, true),
            MemoryPressure::Warning
        );
        assert_eq!(tracker.wait_ms(true), MEASURE_WAIT_MS);
        assert_eq!(
            tracker.observe(totals(10, 0.0, 0), 100_000, false),
            MemoryPressure::Warning
        );
        let steps = [
            (450_000, 0, MemoryPressure::Critical),
            (700_000, 0, MemoryPressure::Critical),
            (850_000, 0, MemoryPressure::Warning),
            (910_000, 0, MemoryPressure::Warning),
            (950_000, 0, MemoryPressure::Normal),
            (1_050_000, 100_000, MemoryPressure::Critical),
        ];
        for (second, (some, full, expected)) in (1u64..).zip(steps) {
            let now_us = second * 1_000_000 + 1_000;
            assert_eq!(
                tracker.observe(totals(some, 0.0, full), now_us, false),
                expected,
                "{second}"
            );
        }
        assert_eq!(tracker.wait_ms(true), ELEVATED_WAIT_MS);
        assert_eq!(
            tracker.observe(totals(5, 0.0, 0), 7_001_000, false),
            MemoryPressure::Critical
        );
    }

    #[test]
    fn pressure_files_watch_the_own_cgroup_first() {
        assert_eq!(
            pressure_files("0::/user.slice/app.scope\n"),
            vec![
                PathBuf::from("/sys/fs/cgroup/user.slice/app.scope/memory.pressure"),
                PathBuf::from(SYSTEM_MEMORY_PRESSURE)
            ]
        );
        for hostile in [
            "0::/\n",
            "0::/a/../b\n",
            "0::relative\n",
            "1:name=systemd:/x\n",
            "",
        ] {
            assert_eq!(
                pressure_files(hostile),
                vec![PathBuf::from(SYSTEM_MEMORY_PRESSURE)]
            );
        }
    }

    #[test]
    fn only_power_supply_uevents_wake_the_hub() {
        let message = concat!(
            "change@/devices/LNXSYSTM:00/ACPI0003:00/power_supply/AC\0",
            "ACTION=change\0SUBSYSTEM=power_supply\0POWER_SUPPLY_ONLINE=0\0"
        )
        .as_bytes();
        assert!(is_power_supply_uevent(message));
        assert!(!is_power_supply_uevent(
            b"add@/devices/usb1\0ACTION=add\0SUBSYSTEM=usb\0"
        ));
        assert!(!is_power_supply_uevent(b"SUBSYSTEM=power_supply_extra\0"));
    }

    #[test]
    fn unplugging_draining_and_replugging_notify_the_hub() {
        let root = tempfile::tempdir().expect("tempdir");
        let root = root.path();
        supply(root, "AC", &[("type", "Mains"), ("online", "1")]);
        supply(
            root,
            "BAT0",
            &[
                ("type", "Battery"),
                ("status", "Charging"),
                ("capacity", "80"),
            ],
        );
        let snapshot = || {
            let (on_battery, battery_level) = power_state(root);
            SystemState {
                on_battery,
                battery_level,
                physical_memory: 8 << 30,
                ..SystemState::default()
            }
        };
        let hub = WatchHub::new(snapshot());
        let hits = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&hits);
        hub.subscribe(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        }));
        let steps: [&[(&str, &str, &str)]; 4] = [
            &[("AC", "online", "0"), ("BAT0", "status", "Discharging")],
            &[("BAT0", "capacity", "20")],
            &[("BAT0", "capacity", "19")],
            &[("AC", "online", "1"), ("BAT0", "status", "Charging")],
        ];
        let mut seen = Vec::new();
        for step in steps {
            for (name, key, value) in step {
                supply(root, name, &[(key, value)]);
            }
            hub.refresh_with(snapshot);
            let state = *hub.state.lock();
            seen.push((
                state.on_battery,
                state.low_battery(),
                hits.load(Ordering::Relaxed),
            ));
        }
        assert_eq!(
            seen,
            vec![
                (true, false, 1),
                (true, true, 2),
                (true, true, 2),
                (false, true, 3)
            ]
        );
    }
}
