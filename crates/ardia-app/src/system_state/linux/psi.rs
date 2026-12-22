use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};

use super::read_at_start;
use crate::system_state::MemoryPressure;

const OWN_CGROUP: &str = "/proc/self/cgroup";
const CGROUP_MOUNT: &str = "/sys/fs/cgroup";
const SYSTEM_MEMORY_PRESSURE: &str = "/proc/pressure/memory";
const PROC_MAGIC: i64 = 0x9fa0;
const CGROUP2_MAGIC: i64 = 0x6367_7270;
const PSI_TRIGGER: &[u8] = b"some 150000 2000000\0";
const SHORTEST_WINDOW_US: u64 = 500_000;
const MEASURE_WAIT_MS: i32 = 1_000;
const ELEVATED_WAIT_MS: i32 = 30_000;
pub(super) const POLLED_WAIT_MS: i32 = 30_000;
const ARMED_WAIT_MS: i32 = 60_000;
pub(super) const NO_PSI: u8 = u8::MAX;

static PSI_LEVEL: AtomicU8 = AtomicU8::new(NO_PSI);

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

pub(super) fn worse(left: MemoryPressure, right: MemoryPressure) -> MemoryPressure {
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
    watched_from: Option<u64>,
    last_seen: Option<u64>,
    measuring: bool,
}

impl PsiTracker {
    fn watching_from(before: PsiTotals) -> Self {
        Self {
            watched_from: Some(before.some),
            last_seen: Some(before.some),
            ..Self::default()
        }
    }

    pub(super) fn observe(
        &mut self,
        totals: PsiTotals,
        now_us: u64,
        triggered: bool,
    ) -> MemoryPressure {
        let went_back = self
            .last_seen
            .replace(totals.some)
            .is_some_and(|last| totals.some < last);
        let stalled_while_watched =
            !went_back && self.watched_from.is_none_or(|from| totals.some > from);
        if went_back || self.watched_from.is_none() {
            self.watched_from = Some(totals.some);
        }
        if triggered {
            if let Some((base, base_us)) = self.baseline {
                let full_went_back =
                    matches!((totals.full, base.full), (Some(now), Some(then)) if now < then);
                if totals.some >= base.some && !full_went_back && now_us >= base_us {
                    let window = now_us - base_us;
                    if window >= SHORTEST_WINDOW_US {
                        let stall = |now: u64, then: u64| (now - then) as f64 / window as f64;
                        let full = match (totals.full, base.full) {
                            (Some(now), Some(then)) => stall(now, then),
                            _ => 0.0,
                        };
                        self.level = classify(stall(totals.some, base.some), full, self.level);
                    }
                }
            }
            if stalled_while_watched {
                self.level = worse(self.level, MemoryPressure::Warning);
            }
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

    pub(super) fn wait_ms(&self, armed: bool) -> i32 {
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
    if let Some(cgroup) = own_cgroup(proc_self_cgroup) {
        let local = if cgroup == "/" {
            format!("{CGROUP_MOUNT}/memory.pressure")
        } else {
            format!("{CGROUP_MOUNT}{cgroup}/memory.pressure")
        };
        files.push(PathBuf::from(local));
    }
    files.push(PathBuf::from(SYSTEM_MEMORY_PRESSURE));
    files
}

pub(super) fn own_pressure_files() -> Vec<PathBuf> {
    pressure_files(&crate::posix::read_lossy(OWN_CGROUP).unwrap_or_default())
}

pub(super) fn read_psi(file: &File) -> Option<PsiTotals> {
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

pub(super) struct PsiSource {
    pub(super) path: PathBuf,
    pub(super) file: File,
    pub(super) armed: bool,
    pub(super) triggered: bool,
    pub(super) tracker: PsiTracker,
}

pub(super) fn open_psi(path: &Path) -> Option<PsiSource> {
    let source = |file, armed, before| PsiSource {
        path: path.to_path_buf(),
        file,
        armed,
        triggered: false,
        tracker: PsiTracker::watching_from(before),
    };
    if let Ok(file) = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        && pressure_filesystem(&file)
        && let Some(before) = read_psi(&file)
        && arm(&file)
    {
        return Some(source(file, true, before));
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let before = read_psi(&file)?;
    Some(source(file, false, before))
}

fn sampled_psi_pressure() -> Option<MemoryPressure> {
    own_pressure_files()
        .iter()
        .filter_map(|path| parse_psi(&crate::posix::read_lossy(path)?))
        .map(|totals| classify_averages(totals, MemoryPressure::Normal))
        .reduce(worse)
}

pub(super) fn psi_pressure() -> Option<MemoryPressure> {
    match PSI_LEVEL.load(Ordering::Acquire) {
        NO_PSI => sampled_psi_pressure(),
        severity => Some(from_severity(severity)),
    }
}

pub(super) fn sync_sources(
    sources: &mut Vec<PsiSource>,
    wanted: &[PathBuf],
    mut open: impl FnMut(&Path) -> Option<PsiSource>,
) {
    sources.retain(|source| wanted.contains(&source.path));
    for path in wanted {
        if !sources.iter().any(|source| source.path == *path)
            && let Some(source) = open(path)
        {
            sources.push(source);
        }
    }
}

pub(super) fn store_level(severity: u8) {
    PSI_LEVEL.store(severity, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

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
            MemoryPressure::Normal,
            "the kernel can fire a fresh trigger before anything stalled"
        );
        assert_eq!(tracker.wait_ms(true), MEASURE_WAIT_MS);
        let fired = 150_000;
        assert_eq!(
            tracker.observe(totals(fired, 0.0, 0), 1_000, true),
            MemoryPressure::Warning
        );
        assert_eq!(tracker.wait_ms(true), MEASURE_WAIT_MS);
        assert_eq!(
            tracker.observe(totals(fired + 10, 0.0, 0), 100_000, false),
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
                tracker.observe(totals(fired + some, 0.0, full), now_us, false),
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
    fn a_trigger_warns_for_a_stall_split_by_a_routine_sample_but_not_for_a_counter_reset() {
        let mut tracker = PsiTracker::default();
        let samples = [
            (1_000_000, 0, false, MemoryPressure::Normal),
            (1_080_000, 60_000_000, false, MemoryPressure::Normal),
            (1_120_000, 60_100_000, false, MemoryPressure::Normal),
            (1_100_000, 60_200_000, true, MemoryPressure::Normal),
            (1_040_000, 60_300_000, true, MemoryPressure::Normal),
            (10, 60_400_000, true, MemoryPressure::Normal),
            (80_010, 120_000_000, false, MemoryPressure::Normal),
            (160_010, 120_300_000, true, MemoryPressure::Warning),
        ];
        for (some, now_us, triggered, expected) in samples {
            assert_eq!(
                tracker.observe(totals(some, 0.0, 0), now_us, triggered),
                expected,
                "{now_us}"
            );
        }

        let mut tracker = PsiTracker::default();
        tracker.observe(totals(0, 0.0, 0), 0, false);
        tracker.observe(totals(150_000, 0.0, 0), 60_000_000, false);
        assert_eq!(
            tracker.observe(totals(150_000, 0.0, 0), 60_001_000, true),
            MemoryPressure::Warning,
            "the whole stall was already in the last routine sample"
        );

        let mut tracker = PsiTracker::watching_from(totals(0, 0.0, 0));
        tracker.observe(totals(150_000, 0.0, 0), 1_000, false);
        assert_eq!(
            tracker.observe(totals(150_000, 0.0, 0), 2_000, true),
            MemoryPressure::Warning,
            "the whole stall fell between arming and the first sample"
        );

        let mut tracker = PsiTracker::watching_from(totals(9_000_000, 0.0, 0));
        for now_us in [1_000, 2_000] {
            assert_eq!(
                tracker.observe(totals(9_000_000, 0.0, 0), now_us, true),
                MemoryPressure::Normal,
                "stalls from before the watch began are not new ones"
            );
        }
        assert_eq!(
            tracker.observe(totals(9_150_000, 0.0, 0), 3_000, true),
            MemoryPressure::Warning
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
        assert_eq!(
            pressure_files("0::/\n"),
            vec![
                PathBuf::from("/sys/fs/cgroup/memory.pressure"),
                PathBuf::from(SYSTEM_MEMORY_PRESSURE)
            ]
        );
        for hostile in ["0::/a/../b\n", "0::relative\n", "1:name=systemd:/x\n", ""] {
            assert_eq!(
                pressure_files(hostile),
                vec![PathBuf::from(SYSTEM_MEMORY_PRESSURE)]
            );
        }
    }

    #[test]
    fn sync_sources_reopens_moved_cgroup_while_preserving_system_tracker() {
        let dir = tempfile::tempdir().expect("tempdir");
        let make = |name: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, "some avg10=0.00 avg60=0.00 avg300=0.00 total=0\n")
                .expect("psi file");
            path
        };
        let cgroup_a = make("cgroup_a");
        let cgroup_b = make("cgroup_b");
        let system = make("system");
        let mut sources = vec![
            open_psi(&cgroup_a).expect("a"),
            open_psi(&system).expect("sys"),
        ];
        sources[1].tracker.observe(totals(0, 45.0, 0), 0, false);
        assert_eq!(sources[1].tracker.level, MemoryPressure::Critical);
        let wanted = vec![cgroup_b.clone(), system.clone()];
        sync_sources(&mut sources, &wanted, open_psi);
        assert_eq!(sources.len(), 2);
        assert!(sources.iter().all(|source| source.path != cgroup_a));
        let sys_source = sources
            .iter()
            .find(|source| source.path == system)
            .expect("system retained");
        assert_eq!(sys_source.tracker.level, MemoryPressure::Critical);
        let b_source = sources
            .iter()
            .find(|source| source.path == cgroup_b)
            .expect("cgroup b opened");
        assert_eq!(b_source.tracker.level, MemoryPressure::Normal);
    }
}
