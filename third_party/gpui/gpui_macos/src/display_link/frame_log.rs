use std::{
    cell::{Cell, RefCell},
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
};

const FRAME_LOG_ENV: &str = "ARDIA_FRAME_LOG";
pub const FRAME_LOG_CAPACITY: usize = 512;
const LATE_SHARE_OF_REFRESH: f64 = 1.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSample {
    pub target: f64,
    pub began: f64,
    pub busy: f64,
}

pub struct FrameRing {
    samples: Box<[FrameSample; FRAME_LOG_CAPACITY]>,
    next: usize,
    len: usize,
    total: u64,
}

impl Default for FrameRing {
    fn default() -> Self {
        Self {
            samples: Box::new([FrameSample::default(); FRAME_LOG_CAPACITY]),
            next: 0,
            len: 0,
            total: 0,
        }
    }
}

impl FrameRing {
    pub fn push(&mut self, sample: FrameSample) {
        self.samples[self.next] = sample;
        self.next = (self.next + 1) % FRAME_LOG_CAPACITY;
        self.len = (self.len + 1).min(FRAME_LOG_CAPACITY);
        self.total += 1;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn clear(&mut self) {
        self.next = 0;
        self.len = 0;
        self.total = 0;
    }

    pub fn samples(&self) -> impl Iterator<Item = &FrameSample> {
        let start = (self.next + FRAME_LOG_CAPACITY - self.len) % FRAME_LOG_CAPACITY;
        (0..self.len).map(move |at| &self.samples[(start + at) % FRAME_LOG_CAPACITY])
    }

    pub fn intervals(&self) -> impl Iterator<Item = f64> + '_ {
        self.samples()
            .zip(self.samples().skip(1))
            .map(|(before, after)| after.target - before.target)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spread {
    pub median: f64,
    pub p95: f64,
    pub max: f64,
}

pub fn spread(values: &mut [f64]) -> Option<Spread> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let at = |share: f64| values[((values.len() - 1) as f64 * share).round() as usize];
    Some(Spread {
        median: at(0.5),
        p95: at(0.95),
        max: values[values.len() - 1],
    })
}

pub fn late_frames(intervals: &[f64], refresh: f64) -> usize {
    if !(refresh.is_finite() && refresh > 0.0) {
        return 0;
    }
    intervals
        .iter()
        .filter(|interval| **interval > refresh * LATE_SHARE_OF_REFRESH)
        .count()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Burst {
    pub display_hz: f64,
    pub rate: Option<(f32, f32, f32)>,
}

pub struct FrameLog {
    path: PathBuf,
    ring: RefCell<FrameRing>,
    woken_at: Cell<Option<f64>>,
    first_present: Cell<Option<f64>>,
    pending: Cell<Option<(f64, f64)>>,
}

impl FrameLog {
    pub fn from_env() -> Option<Self> {
        let path = std::env::var_os(FRAME_LOG_ENV).filter(|path| !path.is_empty())?;
        Some(Self::to(PathBuf::from(path)))
    }

    pub fn to(path: PathBuf) -> Self {
        Self {
            path,
            ring: RefCell::new(FrameRing::default()),
            woken_at: Cell::new(None),
            first_present: Cell::new(None),
            pending: Cell::new(None),
        }
    }

    pub fn woke(&self, now: f64) {
        if self.ring.borrow().is_empty() && self.woken_at.get().is_none() {
            self.woken_at.set(Some(now));
        }
    }

    pub fn begin(&self, target: f64, began: f64) {
        self.pending.set(Some((target, began)));
    }

    pub fn end(&self, ended: f64, drew: bool) {
        let Some((target, began)) = self.pending.take() else {
            return;
        };
        if !drew {
            return;
        }
        if self.first_present.get().is_none()
            && let Some(woken) = self.woken_at.get()
        {
            self.first_present.set(Some(target - woken));
        }
        self.ring.borrow_mut().push(FrameSample {
            target,
            began,
            busy: ended - began,
        });
    }

    pub fn tick(&self, began: f64, ended: f64, drew: bool, display_hz: f64) {
        if drew {
            if self.ring.borrow().is_empty() && self.woken_at.get().is_none() {
                self.woken_at.set(Some(began));
            }
            self.begin(ended, began);
            self.end(ended, true);
        } else if !self.ring.borrow().is_empty() {
            self.flush(Burst {
                display_hz,
                rate: None,
            });
        }
    }

    pub fn flush(&self, burst: Burst) {
        let line = self.summary(burst);
        self.ring.borrow_mut().clear();
        self.woken_at.set(None);
        self.first_present.set(None);
        let Some(line) = line else {
            return;
        };
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = writeln!(file, "{line}");
        }
    }

    pub fn summary(&self, burst: Burst) -> Option<serde_json::Value> {
        let ring = self.ring.borrow();
        if ring.len() < 2 {
            return None;
        }
        let to_ms = |seconds: f64| (seconds * 1000.0 * 1000.0).round() / 1000.0;
        let mut intervals: Vec<f64> = ring.intervals().collect();
        let raw: Vec<f64> = intervals.iter().copied().map(to_ms).collect();
        let mut busy: Vec<f64> = ring.samples().map(|sample| sample.busy).collect();
        let refresh = if burst.display_hz > 0.0 {
            1.0 / burst.display_hz
        } else {
            0.0
        };
        let late = late_frames(&intervals, refresh);
        let interval = spread(&mut intervals)?;
        let busy = spread(&mut busy)?;
        Some(serde_json::json!({
            "frames": ring.total(),
            "display_hz": burst.display_hz,
            "frame_rate_range": burst.rate.map(|(minimum, maximum, preferred)| {
                serde_json::json!({"minimum": minimum, "maximum": maximum, "preferred": preferred})
            }),
            "first_present_ms": self.first_present.get().map(to_ms),
            "interval_ms": {
                "median": to_ms(interval.median),
                "p95": to_ms(interval.p95),
                "max": to_ms(interval.max),
            },
            "late_frames": late,
            "main_thread_ms": {
                "median": to_ms(busy.median),
                "p95": to_ms(busy.p95),
                "max": to_ms(busy.max),
            },
            "intervals_ms": raw,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(log: &FrameLog, every: f64, count: usize, busy: f64) {
        for at in 0..count {
            let target = 1.0 + at as f64 * every;
            log.begin(target, target - 0.01);
            log.end(target - 0.01 + busy, true);
        }
    }

    #[test]
    fn the_ring_keeps_the_newest_samples_in_order_once_full() {
        let mut ring = FrameRing::default();
        for at in 0..FRAME_LOG_CAPACITY + 3 {
            ring.push(FrameSample {
                target: at as f64,
                ..FrameSample::default()
            });
        }
        assert_eq!(ring.len(), FRAME_LOG_CAPACITY);
        assert_eq!(ring.total(), (FRAME_LOG_CAPACITY + 3) as u64);
        let targets: Vec<f64> = ring.samples().map(|sample| sample.target).collect();
        assert_eq!(targets.first(), Some(&3.0));
        assert_eq!(targets.last(), Some(&((FRAME_LOG_CAPACITY + 2) as f64)));
        assert!(ring.intervals().all(|interval| interval == 1.0));
    }

    #[test]
    fn pushing_into_a_full_ring_does_not_grow_it() {
        let mut ring = FrameRing::default();
        let before = std::ptr::from_ref(&*ring.samples);
        for at in 0..FRAME_LOG_CAPACITY * 3 {
            ring.push(FrameSample {
                target: at as f64,
                ..FrameSample::default()
            });
        }
        assert_eq!(std::ptr::from_ref(&*ring.samples), before);
        assert_eq!(ring.len(), FRAME_LOG_CAPACITY);
    }

    #[test]
    fn a_steady_promotion_burst_reports_eight_millisecond_frames_and_none_late() {
        let log = FrameLog::to(PathBuf::from("unused"));
        log.woke(1.0 - 0.004);
        frames(&log, 1.0 / 120.0, 30, 0.002);
        let summary = log
            .summary(Burst {
                display_hz: 120.0,
                rate: Some((80.0, 120.0, 120.0)),
            })
            .expect("a summary");
        assert_eq!(summary["frames"], 30);
        assert_eq!(summary["interval_ms"]["median"], 8.333);
        assert_eq!(summary["late_frames"], 0);
        assert_eq!(summary["main_thread_ms"]["max"], 2.0);
        assert_eq!(summary["first_present_ms"], 4.0);
        assert_eq!(summary["intervals_ms"].as_array().map(Vec::len), Some(29));
    }

    #[test]
    fn a_skipped_refresh_counts_as_a_late_frame() {
        let intervals = [1.0 / 120.0, 2.0 / 120.0, 1.0 / 120.0];
        assert_eq!(late_frames(&intervals, 1.0 / 120.0), 1);
        assert_eq!(late_frames(&intervals, 1.0 / 60.0), 0);
        assert_eq!(late_frames(&intervals, 0.0), 0);
    }

    #[test]
    fn an_update_that_did_not_draw_is_not_a_frame() {
        let log = FrameLog::to(PathBuf::from("unused"));
        log.begin(1.0, 0.99);
        log.end(0.995, false);
        assert!(log.ring.borrow().is_empty());
        log.end(0.995, true);
        assert!(log.ring.borrow().is_empty());
    }

    #[test]
    fn flushing_writes_one_line_per_burst_and_starts_over() {
        let dir = std::env::temp_dir().join(format!("frame-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let path = dir.join("frames.jsonl");
        let _ = std::fs::remove_file(&path);
        let log = FrameLog::to(path.clone());
        frames(&log, 1.0 / 60.0, 5, 0.001);
        log.flush(Burst {
            display_hz: 60.0,
            rate: None,
        });
        assert!(log.ring.borrow().is_empty());
        log.flush(Burst::default());
        frames(&log, 1.0 / 60.0, 3, 0.001);
        log.flush(Burst {
            display_hz: 60.0,
            rate: None,
        });
        let text = std::fs::read_to_string(&path).expect("the log");
        assert_eq!(text.lines().count(), 2);
        let first: serde_json::Value =
            serde_json::from_str(text.lines().next().unwrap_or_default()).expect("json");
        assert_eq!(first["frames"], 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn display_link_ticks_log_drawn_frames_and_flush_on_the_first_idle_tick() {
        let dir = std::env::temp_dir().join(format!("frame-ticks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let path = dir.join("frames.jsonl");
        let _ = std::fs::remove_file(&path);
        let log = FrameLog::to(path.clone());
        for at in 0..4 {
            let began = 1.0 + f64::from(at) / 120.0;
            log.tick(began, began + 0.002, true, 120.0);
        }
        assert_eq!(log.ring.borrow().len(), 4);
        log.tick(2.0, 2.001, false, 120.0);
        log.tick(2.01, 2.011, false, 120.0);
        assert!(log.ring.borrow().is_empty());
        let text = std::fs::read_to_string(&path).expect("the log");
        assert_eq!(text.lines().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spread_reads_the_median_p95_and_max() {
        let mut values: Vec<f64> = (1..=100).map(f64::from).collect();
        values.reverse();
        let spread = spread(&mut values).expect("a spread");
        assert_eq!((spread.median, spread.p95, spread.max), (51.0, 95.0, 100.0));
        assert_eq!(super::spread(&mut []), None);
    }
}
