mod burst;
mod counters;
mod waits;

use super::{Deciding, began_in_period, current_period, ns_at};
use crate::FrameSlot;
use burst::{Burst, DropEvent};
pub(crate) use counters::fps_totals;
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const CAPACITY: usize = 128;
const IN_FLIGHT: usize = 8;
const MAX_INTERVAL_NS: u64 = 2_000_000_000;
static REPORTING: AtomicBool = AtomicBool::new(false);
static EVENTS: Mutex<VecDeque<DropEvent>> = Mutex::new(VecDeque::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameActivity {
    ProfileSwipe,
    TabDrag,
    Scroll,
    Animation,
    Keyboard,
    Click,
    Pointer,
    Gesture,
    Drag,
    Redraw,
}

impl FrameActivity {
    const ALL: [Self; 10] = [
        Self::ProfileSwipe,
        Self::TabDrag,
        Self::Scroll,
        Self::Animation,
        Self::Keyboard,
        Self::Click,
        Self::Pointer,
        Self::Gesture,
        Self::Drag,
        Self::Redraw,
    ];

    pub fn from_input(kind: &str) -> Option<Self> {
        Some(match kind {
            "key_down" | "key_up" | "modifiers_changed" => Self::Keyboard,
            "mouse_down" | "mouse_up" | "mouse_pressure" | "long_press" => Self::Click,
            "mouse_move" | "mouse_exited" => Self::Pointer,
            "scroll" => Self::Scroll,
            "pinch" | "back_gesture" | "touch" => Self::Gesture,
            "drag" | "touch_drag" | "file_drop" => Self::Drag,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::ProfileSwipe => "profile_swipe",
            Self::TabDrag => "tab_drag",
            Self::Scroll => "scroll",
            Self::Animation => "animation",
            Self::Keyboard => "keyboard",
            Self::Click => "click",
            Self::Pointer => "pointer",
            Self::Gesture => "gesture",
            Self::Drag => "drag",
            Self::Redraw => "redraw",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FpsTotals {
    intervals: u64,
    elapsed_us: u64,
    budget_us: u64,
    missed: u64,
    dips: u64,
    displayed: u64,
}

fn rate(intervals: u64, micros: u64) -> f64 {
    (intervals as f64 * 10_000_000.0 / micros.max(1) as f64).round() / 10.0
}

impl FpsTotals {
    const EMPTY: Self = Self {
        intervals: 0,
        elapsed_us: 0,
        budget_us: 0,
        missed: 0,
        dips: 0,
        displayed: 0,
    };

    pub(crate) fn write(self, earlier: Self, fields: &mut Map<String, Value>, prefix: &str) {
        let count = self.intervals.saturating_sub(earlier.intervals);
        if count == 0 {
            return;
        }
        let displayed = self.displayed.saturating_sub(earlier.displayed);
        let budget_us = self.budget_us.saturating_sub(earlier.budget_us);
        let source = if displayed == count {
            "displayed"
        } else if displayed == 0 {
            "submitted"
        } else {
            "mixed"
        };
        for (name, value) in [
            (
                "fps",
                json!(rate(
                    count,
                    self.elapsed_us.saturating_sub(earlier.elapsed_us)
                )),
            ),
            ("target_hz", json!(rate(count, budget_us))),
            (
                "frame_budget_ms",
                json!((budget_us as f64 / count as f64).round() / 1000.0),
            ),
            ("fps_intervals", count.into()),
            ("fps_source", source.into()),
            (
                "missed_refreshes",
                self.missed.saturating_sub(earlier.missed).into(),
            ),
            ("fps_dips", self.dips.saturating_sub(earlier.dips).into()),
        ] {
            fields.insert(format!("{prefix}{name}"), value);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowFps {
    total: FpsTotals,
    activity: [FpsTotals; FrameActivity::ALL.len()],
}

impl WindowFps {
    const EMPTY: Self = Self {
        total: FpsTotals::EMPTY,
        activity: [FpsTotals::EMPTY; FrameActivity::ALL.len()],
    };

    pub(crate) fn write(&self, earlier: &Self, fields: &mut Map<String, Value>, prefix: &str) {
        self.total.write(earlier.total, fields, prefix);
        for kind in FrameActivity::ALL {
            let index = kind as usize;
            if self.activity[index].intervals > earlier.activity[index].intervals {
                self.activity[index].write(
                    earlier.activity[index],
                    fields,
                    &format!("{prefix}{}_", kind.name()),
                );
            }
        }
    }
}

pub(super) fn cadence_bytes() -> usize {
    counters::bytes() + std::mem::size_of_val(&REPORTING) + std::mem::size_of_val(&EVENTS)
}

#[derive(Clone, Copy)]
struct Demand {
    site: Option<&'static std::panic::Location<'static>>,
    activity: FrameActivity,
    continuous: bool,
    generation: u32,
    budget_ns: u64,
    work_ns: u64,
    period: u64,
    at_ns: u64,
    end_ns: u64,
    waits: waits::FrameWaits,
}

#[cfg(test)]
pub(super) fn reset() {
    counters::reset();
    report_fps(false);
}

pub(crate) fn report_fps(enabled: bool) {
    let mut queue = EVENTS.lock();
    if enabled {
        queue.retain(|event| began_in_period(event.frame.at_ns, event.frame.period));
        let additional = CAPACITY - queue.len();
        queue.reserve(additional);
    } else {
        queue.clear();
    }
    REPORTING.store(enabled, Ordering::Release);
}

pub(crate) fn take_fps_events(since_ns: u64) -> Vec<(&'static str, Map<String, Value>)> {
    let mut batch = Vec::new();
    batch.extend(EVENTS.lock().drain(..));
    batch
        .into_iter()
        .filter(|e| e.frame.at_ns >= since_ns && e.frame.period == current_period())
        .map(|e| {
            let kind = if e.gap_us == 0 {
                crate::report::SLOW_FRAME_EVENT
            } else {
                crate::report::FPS_EVENT
            };
            (kind, e.fields())
        })
        .collect()
}

struct EarlyDisplay {
    id: usize,
    at: Duration,
    received: Instant,
    period: u64,
}

#[derive(Default)]
struct Stream {
    active: bool,
    last_slow_report: Option<(Demand, u64)>,
    generation: u32,
    pending: [Option<(usize, Demand)>; IN_FLIGHT],
    early: Option<EarlyDisplay>,
    len: usize,
    metal: bool,
    last_submission: Option<(Duration, Demand)>,
    last_at: Duration,
    last: Option<Demand>,
    debt_ns: i64,
    burst: Option<Burst>,
}

struct Interval {
    frame: Demand,
    activity: FrameActivity,
    gap_us: u64,
    missed: u64,
    first: bool,
}

#[derive(Default)]
struct Observed {
    interval: Option<Interval>,
    ended: Option<Burst>,
}

impl Stream {
    fn discontinuity(&mut self) -> Observed {
        self.debt_ns = 0;
        Observed {
            interval: None,
            ended: self.burst.take(),
        }
    }

    fn queue(&mut self, id: usize, frame: Demand) {
        if self.pending[..self.len]
            .iter()
            .flatten()
            .any(|(key, _)| *key == id)
        {
            self.len = 0;
            self.last = None;
            return;
        }
        if self.len == IN_FLIGHT {
            self.len = 0;
            self.last = None;
        }
        self.pending[self.len] = Some((id, frame));
        self.len += 1;
    }

    fn take(&mut self, id: usize) -> Option<Demand> {
        let index = self.pending[..self.len]
            .iter()
            .position(|item| item.is_some_and(|(key, _)| key == id))?;
        let (_, frame) = self.pending[index].take()?;
        self.pending.copy_within(index + 1..self.len, 0);
        self.len -= index + 1;
        Some(frame)
    }

    fn observe(&mut self, at: Duration, frame: Option<Demand>) -> Observed {
        if at <= self.last_at {
            return Observed::default();
        }
        let last = std::mem::replace(&mut self.last_at, at);
        let previous = std::mem::replace(&mut self.last, frame);
        let (Some(previous), Some(frame)) = (previous, frame) else {
            return self.discontinuity();
        };
        let gap_ns = u64::try_from((at - last).as_nanos()).unwrap_or(u64::MAX);
        if previous.budget_ns != frame.budget_ns
            || previous.period != frame.period
            || previous.generation != frame.generation
            || (!previous.continuous
                && (previous.activity != frame.activity
                    || !matches!(
                        previous.activity,
                        FrameActivity::Scroll
                            | FrameActivity::ProfileSwipe
                            | FrameActivity::TabDrag
                            | FrameActivity::Gesture
                            | FrameActivity::Drag
                    )))
            || (!previous.continuous && gap_ns > previous.budget_ns * 6)
            || gap_ns > MAX_INTERVAL_NS
        {
            return self.discontinuity();
        }
        let activity = previous.activity;
        let budget = frame.budget_ns as i64;
        let elapsed = gap_ns as i64 + self.debt_ns;
        let missed = ((elapsed + budget / 2) / budget - 1).max(0);
        self.debt_ns = (elapsed - (1 + missed) * budget).clamp(-budget / 2, budget / 2);
        let gap_us = gap_ns / 1_000;
        let missed = missed as u64;
        let frame = Demand {
            site: frame.site.or(previous.site),
            waits: waits::of_ns(gap_us, frame.work_ns, previous.end_ns, frame.at_ns),
            ..frame
        };
        let mut first = false;
        let metal = self.metal;
        let mut ended = self.burst.take_if(|burst| burst.displayed != metal);
        if missed > 0 {
            match &mut self.burst {
                Some(burst) => burst.extend(gap_us, missed),
                None => {
                    first = true;
                    self.burst = Some(Burst::open(frame, activity, metal, gap_us, missed));
                }
            }
        } else if self
            .burst
            .as_mut()
            .is_some_and(|burst| burst.settle(gap_us))
        {
            ended = self.burst.take();
        }
        Observed {
            interval: Some(Interval {
                frame,
                activity,
                gap_us,
                missed,
                first,
            }),
            ended,
        }
    }
}

pub struct FrameCadence {
    slot: FrameSlot,
    stream: Mutex<Stream>,
    interrupted: AtomicBool,
}

impl FrameCadence {
    pub fn new(slot: FrameSlot) -> Self {
        Self {
            slot,
            stream: Mutex::new(Stream::default()),
            interrupted: AtomicBool::new(false),
        }
    }

    fn try_stream(&self) -> Option<parking_lot::MutexGuard<'_, Stream>> {
        let Some(mut stream) = self.stream.try_lock() else {
            self.interrupted.store(true, Ordering::Release);
            return None;
        };
        if self.interrupted.load(Ordering::Acquire)
            && self.interrupted.swap(false, Ordering::AcqRel)
        {
            self.restart(&mut stream);
        }
        Some(stream)
    }

    fn restart(&self, stream: &mut Stream) {
        let burst = stream.burst.take();
        *stream = Stream::default();
        if let Some(burst) = burst {
            self.report_burst(burst);
        }
    }

    #[cfg(test)]
    pub fn submit(
        &self,
        refresh: Option<Duration>,
        next: Option<FrameActivity>,
        work: Duration,
        drawable: Option<usize>,
    ) {
        let start = super::clock_now();
        self.submit_frame(
            refresh,
            next.unwrap_or(FrameActivity::Redraw),
            next.is_some(),
            None,
            (start..start + work, work),
            drawable,
        );
    }

    pub fn end_demand(&self) {
        if let Some(mut stream) = self.try_stream() {
            stream.early = None;
            stream.last_slow_report = None;
            if std::mem::take(&mut stream.active) {
                stream.generation = stream.generation.wrapping_add(1);
            }
            self.report_idle_burst(&mut stream);
        }
    }

    fn frame_start(at: Instant) -> Option<(u64, u64)> {
        let period = current_period();
        let ns = ns_at(at);
        (at >= super::base() && began_in_period(ns, period)).then_some((ns, period))
    }

    pub fn in_current_period(at: Instant) -> bool {
        Self::frame_start(at).is_some()
    }

    pub fn submit_frame(
        &self,
        refresh: Option<Duration>,
        activity: FrameActivity,
        continuous: bool,
        site: Option<&'static std::panic::Location<'static>>,
        (work, active): (std::ops::Range<Instant>, Duration),
        drawable: Option<usize>,
    ) {
        let Some(mut stream) = self.try_stream() else {
            return;
        };
        let Some(budget_ns) = refresh
            .and_then(|d| u64::try_from(d.as_nanos()).ok())
            .filter(|n| (1_000_000..=100_000_000).contains(n))
        else {
            self.restart(&mut stream);
            return;
        };
        let Some((at_ns, period)) =
            Self::frame_start(work.start).filter(|_| work.end >= work.start)
        else {
            self.restart(&mut stream);
            return;
        };
        let stamp = ns_at(work.end);
        let demand = Demand {
            budget_ns,
            activity,
            continuous,
            generation: stream.generation,
            site,
            work_ns: u64::try_from(active.as_nanos()).unwrap_or(u64::MAX),
            period,
            at_ns,
            end_ns: stamp,
            waits: waits::FrameWaits::default(),
        };
        stream.active = true;
        if demand.work_ns <= budget_ns {
            stream.last_slow_report = None;
        } else if !stream.last_slow_report.is_some_and(|(prev, submitted)| {
            prev.period == period
                && prev.budget_ns == budget_ns
                && prev.activity == activity
                && stamp.saturating_sub(submitted) < 100_000_000
        }) && self.enqueue(DropEvent::slow(self.slot, demand, activity))
        {
            stream.last_slow_report = Some((demand, stamp));
        }
        let submitted = Duration::from_nanos(stamp);
        let previous = stream.last_submission.replace((submitted, demand));
        if stream.metal != drawable.is_some() {
            stream.len = 0;
            stream.early = None;
            stream.metal = false;
            if let Some((at, frame)) = previous {
                stream.last_at = at;
                stream.last = Some(frame);
                self.observe(&mut stream, submitted, Some(demand));
            }
            if drawable.is_some() {
                stream.last_at = Duration::ZERO;
                stream.last = None;
                stream.metal = true;
            } else {
                return;
            }
        }
        if let Some(id) = drawable {
            stream.queue(id, demand);
            if let Some(early) = stream.early.take() {
                let frame =
                    if early.id == id && early.period == period && work.start <= early.received {
                        stream.take(id)
                    } else {
                        None
                    };
                self.observe(&mut stream, early.at, frame);
            }
        } else {
            self.observe(&mut stream, submitted, Some(demand));
        }
    }

    pub fn displayed(&self, id: usize, at: Duration) {
        if let Some(mut stream) = self.try_stream()
            && (stream.metal || !stream.active)
            && at > stream.last_at
            && stream.early.as_ref().is_none_or(|early| early.at != at)
        {
            stream.metal = true;
            if let Some(early) = stream.early.take_if(|early| early.at < at) {
                self.observe(&mut stream, early.at, None);
            }
            let frame = stream.take(id);
            if frame.is_some() || stream.early.is_some() {
                self.observe(&mut stream, at, frame);
            } else {
                stream.early = Some(EarlyDisplay {
                    id,
                    at,
                    received: super::clock_now(),
                    period: current_period(),
                });
            }
            self.report_idle_burst(&mut stream);
        }
    }

    fn report_idle_burst(&self, stream: &mut Stream) {
        if !stream.active
            && stream.len == 0
            && let Some(burst) = stream.burst.take()
        {
            self.report_burst(burst);
        }
    }

    fn observe(&self, stream: &mut Stream, at: Duration, demand: Option<Demand>) {
        let displayed = stream.metal;
        let Observed { interval, ended } = stream.observe(at, demand);
        let Some(_deciding) = Deciding::begin() else {
            return;
        };
        if let Some(burst) = ended {
            self.report_burst(burst);
        }
        let Some(Interval {
            frame,
            activity,
            gap_us,
            missed,
            first,
        }) = interval
        else {
            return;
        };
        if !began_in_period(frame.at_ns, frame.period) {
            return;
        }
        counters::for_activity(self.slot, activity).record(
            gap_us,
            frame.budget_ns / 1_000,
            missed,
            first,
            displayed,
        );
    }

    fn report_burst(&self, burst: Burst) {
        if began_in_period(burst.frame.at_ns, burst.frame.period) {
            self.enqueue(burst.into_event(self.slot));
        }
    }

    fn enqueue(&self, event: DropEvent) -> bool {
        if !REPORTING.load(Ordering::Acquire) {
            return false;
        }
        if let Some(mut events) = EVENTS.try_lock()
            && REPORTING.load(Ordering::Relaxed)
            && events.len() < CAPACITY
        {
            let wake = events.is_empty();
            events.push_back(event);
            drop(events);
            if wake {
                crate::wake_reporter();
            }
            return true;
        }
        false
    }
}

impl Drop for FrameCadence {
    fn drop(&mut self) {
        if let Some(burst) = self.stream.get_mut().burst.take() {
            self.report_burst(burst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        TELEMETRY_INTERVAL, record,
        report::{FPS_EVENT, Telemetry},
    };

    #[test]
    fn refreshing_reporting_keeps_only_eligible_new_period_work() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let emit = |ms| {
            FrameCadence::new(FrameSlot::Main).submit(
                Some(Duration::from_millis(10)),
                None,
                Duration::from_millis(ms),
                None,
            )
        };
        report_fps(true);
        emit(11);
        record::begin_period(|| ());
        emit(12);
        clock.advance(Duration::from_millis(20));
        let cutoff = record::now_ns();
        emit(13);
        report_fps(true);
        let events = take_fps_events(cutoff);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1["work_us"], 13_000);
        emit(14);
        report_fps(false);
        assert!(EVENTS.lock().is_empty());
    }

    #[test]
    fn sub_microsecond_jitter_does_not_accumulate_missed_refreshes() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let budget = Duration::from_nanos(16_666_666);
        let frame = || {
            cadence.submit(
                Some(budget),
                Some(FrameActivity::Animation),
                Duration::ZERO,
                None,
            )
        };
        frame();
        for _ in 0..8_334 {
            for ns in [16_666_332, 16_667_000] {
                clock.advance(Duration::from_nanos(ns));
                frame();
            }
        }
        let row = fps_totals()[FrameSlot::Main as usize].total;
        assert_eq!((row.intervals, row.missed, row.dips), (16_668, 0, 0));
        clock.advance(budget * 2);
        frame();
        assert_eq!(fps_totals()[FrameSlot::Main as usize].total.missed, 1);
    }

    #[test]
    fn a_dip_wakes_the_reporter_when_its_burst_ends_and_counts_each_loss() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        *EVENTS.lock() = VecDeque::new();
        let clock = record::freeze_clock(1_000_000);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = |epoch| reporter.tick(epoch, clock.now(), TELEMETRY_INTERVAL);
        assert!(tick(Some("a")).is_empty());
        assert!(EVENTS.lock().capacity() >= CAPACITY);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let submit = |n| {
            cadence.submit(
                Some(Duration::from_nanos(8_333_333)),
                Some(FrameActivity::ProfileSwipe),
                Duration::from_micros(2750),
                Some(n as usize),
            );
            cadence.displayed(n as usize, Duration::from_nanos(n * 8_333_333_u64));
        };
        submit(1);
        submit(2);
        submit(2);
        submit(1);
        assert!(tick(Some("a")).is_empty());
        submit(4);
        assert!(!crate::wait_report_wake(Some(Duration::ZERO)));
        for n in [7, 8, 9] {
            submit(n);
        }
        assert!(!crate::wait_report_wake(Some(Duration::ZERO)));
        assert!(tick(Some("a")).is_empty());
        submit(10);
        assert!(crate::wait_report_wake(Some(Duration::ZERO)));
        let events = tick(Some("a"));
        assert_eq!(events.len(), 1);
        let (name, fields) = &events[0];
        assert_eq!(*name, FPS_EVENT);
        assert_eq!(fields["target_hz"], 120.0);
        assert_eq!(fields["fps"], 60.0);
        assert_eq!(fields["fps_source"], "displayed");
        assert_eq!(fields["missed_refreshes"], 1);
        assert_eq!(fields["activity"], "profile_swipe");
        assert_eq!(fields["burst_frames"], 2);
        assert_eq!(fields["burst_missed"], 3);
        assert_eq!(fields["burst_worst_gap_us"], 24_999);
        for n in [12, 13, 14] {
            submit(n);
        }
        assert!(tick(Some("a")).is_empty());
        submit(15);
        let events = tick(Some("a"));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1["burst_frames"], 1);
        assert_eq!(events[0].1["burst_missed"], 1);
        let window = fps_totals()[FrameSlot::Main as usize];
        let row = window.total;
        assert_eq!(row, window.activity[FrameActivity::ProfileSwipe as usize]);
        assert_eq!((row.intervals, row.missed, row.dips), (10, 4, 2));
        submit(18);
        assert!(tick(Some("b")).is_empty());
        assert!(tick(Some("b")).is_empty());
        assert!(tick(None).is_empty());
        submit(19);
        submit(21);
        cadence.end_demand();
        assert!(EVENTS.lock().is_empty());
    }

    #[test]
    fn displayed_drawables_keep_their_own_work_and_count_skipped_presentations() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = || reporter.tick(Some("a"), clock.now(), TELEMETRY_INTERVAL);
        assert!(tick().is_empty());
        let cadence = FrameCadence::new(FrameSlot::Main);
        let budget = Duration::from_millis(10);
        let submit = |id, activity| {
            cadence.submit(
                Some(budget),
                Some(activity),
                Duration::from_millis(id as u64 + 1),
                Some(id),
            )
        };
        submit(0, FrameActivity::ProfileSwipe);
        submit(1, FrameActivity::TabDrag);
        submit(2, FrameActivity::Animation);
        cadence.displayed(0, budget);
        cadence.displayed(1, budget * 3);
        assert!(tick().is_empty());
        cadence.displayed(2, budget * 4);
        submit(3, FrameActivity::Scroll);
        submit(4, FrameActivity::Keyboard);
        cadence.displayed(4, budget * 6);
        cadence.displayed(3, budget * 5);
        cadence.displayed(4, budget * 6);
        let window = fps_totals()[FrameSlot::Main as usize];
        assert_eq!((window.total.intervals, window.total.missed), (3, 2));
        assert_eq!(
            window.activity[FrameActivity::TabDrag as usize].intervals,
            1
        );
        assert_eq!(window.activity[FrameActivity::Animation as usize].missed, 1);
        assert_eq!(window.activity[FrameActivity::Scroll as usize].intervals, 0);
        cadence.end_demand();
        let events = tick();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1["activity"], "profile_swipe");
        assert_eq!(events[0].1["work_us"], 2_000);
        assert_eq!(events[0].1["burst_missed"], 2);
    }

    #[test]
    fn displayed_before_submission_pairs_once_with_its_own_work() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = || reporter.tick(Some("a"), clock.now(), TELEMETRY_INTERVAL);
        assert!(tick().is_empty());
        let cadence = FrameCadence::new(FrameSlot::Main);
        let budget = Duration::from_millis(10);
        let delayed = |id, activity, at, work| {
            let start = clock.now();
            let active = Duration::from_millis(work);
            let end = clock.advance(budget + active);
            cadence.displayed(id, budget * at);
            clock.advance(budget);
            cadence.submit_frame(
                Some(budget),
                activity,
                true,
                None,
                (start..end, active),
                Some(id),
            );
        };
        delayed(1, FrameActivity::ProfileSwipe, 1, 1);
        delayed(2, FrameActivity::TabDrag, 3, 2);
        cadence.displayed(2, budget * 3);
        assert!(tick().is_empty());
        cadence.submit(
            Some(budget),
            Some(FrameActivity::Scroll),
            Duration::ZERO,
            Some(3),
        );
        cadence.displayed(3, budget * 4);
        let window = fps_totals()[FrameSlot::Main as usize];
        assert_eq!((window.total.intervals, window.total.missed), (2, 1));
        assert_eq!(
            window.activity[FrameActivity::TabDrag as usize].intervals,
            1
        );
        cadence.end_demand();
        let events = tick();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1["activity"], "profile_swipe");
        assert_eq!(events[0].1["work_us"], 2_000);
        assert_eq!(events[0].1["fps_source"], "displayed");
        assert_eq!(events[0].1["burst_missed"], 1);
    }

    #[test]
    fn early_display_never_matches_a_later_frame_or_consent_period() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = |epoch| reporter.tick(Some(epoch), clock.now(), TELEMETRY_INTERVAL);
        assert!(tick("a").is_empty());
        let cadence = FrameCadence::new(FrameSlot::Main);
        let budget = Duration::from_millis(10);
        let submit = |id| {
            cadence.submit(
                Some(budget),
                Some(FrameActivity::Scroll),
                Duration::ZERO,
                Some(id),
            )
        };
        cadence.displayed(0, budget);
        clock.advance(budget);
        submit(0);
        submit(1);
        cadence.displayed(1, budget * 3);
        assert!(tick("a").is_empty());
        cadence.displayed(2, budget * 4);
        assert!(tick("b").is_empty());
        submit(2);
        submit(3);
        cadence.displayed(3, budget * 6);
        assert!(tick("b").is_empty());
        submit(4);
        cadence.displayed(4, budget * 7);
        let row = fps_totals()[FrameSlot::Main as usize].total;
        assert_eq!((row.intervals, row.missed), (1, 0));
    }

    #[test]
    fn lost_measurements_never_invent_display_stalls() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let _clock = record::freeze_clock(1_000_000);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let budget = Duration::from_millis(10);
        let submit = |id| {
            cadence.submit(
                Some(budget),
                Some(FrameActivity::ProfileSwipe),
                Duration::ZERO,
                Some(id),
            )
        };
        let show = |id, n| cadence.displayed(id, budget * n);
        submit(1);
        show(1, 1);
        submit(2);
        {
            let _busy = cadence.stream.lock();
            show(2, 2);
        }
        submit(3);
        show(3, 3);
        submit(4);
        show(99, 4);
        show(4, 5);
        {
            let _busy = cadence.stream.lock();
            submit(5);
        }
        submit(6);
        show(6, 7);
        for id in 7..=7 + IN_FLIGHT {
            submit(id);
        }
        show(7 + IN_FLIGHT, 20);
        submit(40);
        submit(40);
        show(40, 22);
        submit(41);
        show(41, 23);
        submit(42);
        show(42, 24);
        let row = fps_totals()[FrameSlot::Main as usize].total;
        assert_eq!((row.intervals, row.missed, row.dips), (1, 0, 0));
    }

    #[test]
    fn profile_swipes_measure_handoffs_on_the_submission_clock() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let budget = Duration::from_nanos(8_333_333);
        let submit = |id, ticks| {
            clock.advance(budget * ticks);
            cadence.submit(
                Some(budget),
                Some(FrameActivity::ProfileSwipe),
                Duration::ZERO,
                id,
            );
        };
        submit(Some(1), 1);
        cadence.displayed(1, Duration::from_secs(60));
        submit(None, 2);
        submit(Some(2), 2);
        cadence.displayed(2, Duration::from_secs(60) + budget * 4);
        submit(Some(3), 1);
        cadence.displayed(3, Duration::from_secs(60) + budget * 5);
        let row = fps_totals()[FrameSlot::Main as usize].total;
        assert_eq!((row.intervals, row.missed, row.displayed), (3, 2, 1));
    }

    #[test]
    fn single_frame_work_and_interactive_swipes_have_distinct_reports() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = || reporter.tick(Some("a"), clock.now(), TELEMETRY_INTERVAL);
        assert!(tick().is_empty());
        let cadence = FrameCadence::new(FrameSlot::Main);
        let emit = |activity, us| {
            let start = clock.now();
            let work = Duration::from_micros(us);
            cadence.submit_frame(
                Some(Duration::from_nanos(8_333_333)),
                activity,
                false,
                Some(std::panic::Location::caller()),
                (start..clock.advance(work), work),
                None,
            );
        };
        emit(FrameActivity::from_input("key_down").unwrap(), 9_200);
        let events = tick();
        assert_eq!(events.len(), 1);
        let (name, fields) = &events[0];
        assert_eq!(*name, crate::report::SLOW_FRAME_EVENT);
        assert_eq!(fields["activity"], "keyboard");
        assert_eq!(fields["component"], "ui");
        assert_eq!(fields["work_us"], 9_200);
        assert!(!fields.contains_key("fps"));
        assert_eq!(FrameActivity::from_input("unknown"), None);
        clock.advance(Duration::from_secs(1));
        emit(FrameActivity::ProfileSwipe, 2_000);
        clock.advance(Duration::from_micros(14_666));
        emit(FrameActivity::ProfileSwipe, 2_000);
        cadence.end_demand();
        let events = tick();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, FPS_EVENT);
        let mut fields = Map::new();
        fps_totals()[FrameSlot::Main as usize].write(&WindowFps::EMPTY, &mut fields, "");
        assert_eq!(fields["profile_swipe_fps"], 60.0);
        assert_eq!(fields["profile_swipe_frame_budget_ms"], 8.333);
        assert_eq!(fields["profile_swipe_fps_source"], "submitted");
        assert_eq!(fields["profile_swipe_missed_refreshes"], 1);
    }

    #[test]
    fn a_drop_splits_its_gap_into_draw_work_and_the_main_thread_wait_before_it() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = || reporter.tick(Some("a"), clock.now(), TELEMETRY_INTERVAL);
        assert!(tick().is_empty());
        let cadence = FrameCadence::new(FrameSlot::Main);
        let draw = |us| {
            let start = clock.now();
            let work = Duration::from_micros(us);
            cadence.submit_frame(
                Some(Duration::from_nanos(8_333_333)),
                FrameActivity::ProfileSwipe,
                false,
                None,
                (start..clock.advance(work), work),
                None,
            );
        };
        draw(2_000);
        clock.advance(Duration::from_micros(14_000));
        draw(9_440);
        cadence.end_demand();
        let events = tick();
        let (_, drop) = events
            .iter()
            .find(|(name, _)| *name == FPS_EVENT)
            .expect("the stall drops a frame");
        assert_eq!(drop["frame_gap_us"], 23_440);
        assert_eq!(drop["work_us"], 9_440);
        assert_eq!(drop["pre_draw_wait_us"], 14_000);
        assert_eq!(drop["between_frames_us"], 14_000);
        let (_, slow) = events
            .iter()
            .find(|(name, _)| *name == crate::report::SLOW_FRAME_EVENT)
            .expect("the long draw is a slow frame");
        assert!(!slow.contains_key("pre_draw_wait_us"));
    }

    #[test]
    fn work_spanning_a_consent_change_cannot_seed_cadence_or_report() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = |epoch| reporter.tick(Some(epoch), clock.now(), TELEMETRY_INTERVAL);
        let submit = |start, drawable, continuous| {
            let work = Duration::from_millis(15);
            cadence.submit_frame(
                Some(Duration::from_millis(10)),
                FrameActivity::Keyboard,
                continuous,
                None,
                (start..clock.advance(work), work),
                drawable,
            )
        };
        let start = clock.now();
        clock.advance(Duration::from_millis(5));
        assert!(tick("a").is_empty());
        submit(start, None, true);
        assert!(tick("a").is_empty());
        let old = clock.now();
        clock.advance(Duration::from_millis(5));
        assert!(tick("b").is_empty());
        assert!(!FrameCadence::in_current_period(old));
        assert!(FrameCadence::in_current_period(clock.now()));
        submit(old, Some(1), true);
        cadence.displayed(1, Duration::from_millis(20));
        assert!(tick("b").is_empty());
        submit(clock.now(), Some(2), false);
        cadence.displayed(2, Duration::from_millis(40));
        let events = tick("b");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, crate::report::SLOW_FRAME_EVENT);
        assert_eq!(fps_totals()[FrameSlot::Main as usize].total.intervals, 0);
    }

    #[test]
    fn ending_demand_preserves_in_flight_gaps_and_excludes_idle_time() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for metal in [false, true] {
            record::reset_for_tests();
            let clock = record::freeze_clock(1_000_000);
            let mut reporter = Telemetry::new(clock.now());
            let mut tick = || reporter.tick(Some("a"), clock.now(), TELEMETRY_INTERVAL);
            assert!(tick().is_empty());
            let cadence = FrameCadence::new(FrameSlot::Main);
            let budget = Duration::from_millis(10);
            let animate = |id| {
                cadence.submit(
                    Some(budget),
                    Some(FrameActivity::Animation),
                    Duration::ZERO,
                    metal.then_some(id),
                )
            };
            animate(1);
            clock.advance(budget * 2);
            animate(2);
            cadence.end_demand();
            clock.advance(Duration::from_millis(300));
            let work = Duration::from_millis(15);
            cadence.submit_frame(
                Some(budget),
                FrameActivity::Keyboard,
                false,
                None,
                (clock.now()..clock.advance(work), work),
                metal.then_some(3),
            );
            if metal {
                cadence.displayed(1, budget);
                cadence.displayed(2, budget * 3);
                cadence.displayed(3, Duration::from_millis(345));
            }
            let events = tick();
            assert_eq!(events.len(), 2, "metal={metal}");
            let slow = events
                .iter()
                .find(|(name, _)| *name == crate::report::SLOW_FRAME_EVENT)
                .unwrap();
            assert_eq!(slow.1["activity"], "keyboard");
            let gap = events.iter().find(|(name, _)| *name == FPS_EVENT).unwrap();
            assert_eq!(gap.1["frame_gap_us"], 20_000);
            let row = fps_totals()[FrameSlot::Main as usize].total;
            assert_eq!((row.intervals, row.missed), (1, 1));
        }
    }

    #[test]
    fn isolated_hover_redraws_do_not_create_demand_between_pointer_events() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        report_fps(true);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let redraw = |activity, continuous| {
            let now = clock.advance(Duration::from_millis(50));
            cadence.submit_frame(
                Some(Duration::from_nanos(16_666_667)),
                activity,
                continuous,
                None,
                (now..now, Duration::ZERO),
                None,
            );
        };
        redraw(FrameActivity::Pointer, false);
        redraw(FrameActivity::Pointer, false);
        assert!(take_fps_events(0).is_empty());
        assert_eq!(fps_totals()[FrameSlot::Main as usize].total.intervals, 0);
        for (activity, continuous) in [
            (FrameActivity::Pointer, true),
            (FrameActivity::Scroll, false),
            (FrameActivity::Drag, false),
        ] {
            cadence.end_demand();
            redraw(activity, continuous);
            redraw(activity, continuous);
            cadence.end_demand();
            let events = take_fps_events(0);
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].1["missed_refreshes"], 2);
        }
    }

    #[test]
    fn a_busy_queue_does_not_suppress_the_next_slow_frame() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        report_fps(true);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let redraw = || {
            let work = Duration::from_millis(20);
            cadence.submit_frame(
                Some(Duration::from_millis(10)),
                FrameActivity::Keyboard,
                false,
                None,
                (clock.now()..clock.advance(work), work),
                None,
            );
        };
        {
            let _busy = EVENTS.lock();
            redraw();
        }
        clock.advance(Duration::from_millis(60));
        redraw();
        assert_eq!(take_fps_events(0).len(), 1);
        redraw();
        assert!(take_fps_events(0).is_empty());
    }

    #[test]
    fn an_animation_cannot_hide_an_isolated_slow_redraw() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = |epoch| reporter.tick(Some(epoch), clock.now(), TELEMETRY_INTERVAL);
        assert!(tick("a").is_empty());
        let cadence = FrameCadence::new(FrameSlot::Main);
        let budget = Duration::from_nanos(16_666_666);
        let animate = || {
            cadence.submit(
                Some(budget),
                Some(FrameActivity::Animation),
                Duration::ZERO,
                None,
            )
        };
        let redraw = || {
            let work = Duration::from_millis(18);
            cadence.submit_frame(
                Some(budget),
                FrameActivity::Keyboard,
                false,
                None,
                (clock.now()..clock.advance(work), work),
                None,
            )
        };
        animate();
        clock.advance(Duration::from_millis(2));
        redraw();
        let events = tick("a");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, crate::report::SLOW_FRAME_EVENT);
        redraw();
        assert!(tick("a").is_empty());
        animate();
        clock.advance(Duration::from_secs(3));
        redraw();
        let events = tick("a");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, crate::report::SLOW_FRAME_EVENT);
        animate();
        assert!(tick("b").is_empty());
        redraw();
        assert_eq!(tick("b").len(), 1);
    }

    #[test]
    fn scene_only_intervals_reach_the_summary_once_without_inventing_draws() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = || reporter.tick(Some("a"), clock.now(), TELEMETRY_INTERVAL);
        assert!(tick().is_empty());
        let cadence = FrameCadence::new(FrameSlot::Main);
        for ms in [10, 30] {
            cadence.submit(
                Some(Duration::from_millis(10)),
                Some(FrameActivity::Animation),
                Duration::ZERO,
                Some(ms),
            );
            cadence.displayed(ms, Duration::from_millis(ms as u64));
        }
        clock.advance(TELEMETRY_INTERVAL);
        let events = tick();
        let summary = &events
            .iter()
            .find(|(name, _)| *name == crate::report::PERF_EVENT)
            .unwrap()
            .1;
        assert_eq!(summary["frame_main_animation_fps"], 50.0);
        assert_eq!(summary["frame_main_missed_refreshes"], 1);
        assert!(!summary.contains_key("frame_main_frames"));
        clock.advance(TELEMETRY_INTERVAL);
        assert!(
            tick()
                .iter()
                .all(|(_, fields)| !fields.contains_key("frame_main_fps"))
        );
    }

    #[test]
    fn idle_hidden_screens_and_display_changes_do_not_report_dips() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let cadence = FrameCadence::new(FrameSlot::Settings);
        let active = Some(FrameActivity::Animation);
        let emit = |hz: u32, next, ms| {
            clock.advance(Duration::from_millis(ms));
            cadence.submit(
                (hz > 0).then(|| Duration::from_secs(1) / hz),
                next,
                Duration::ZERO,
                None,
            );
        };
        emit(60, None, 0);
        emit(60, active, 450);
        emit(60, active, 17);
        emit(120, active, 17);
        emit(0, active, 800);
        emit(144, active, 600);
        emit(144, active, 7);
        emit(144, None, 14);
        emit(144, None, 90);
        let row = fps_totals()[FrameSlot::Settings as usize].total;
        assert_eq!((row.intervals, row.missed, row.displayed), (3, 1, 0));
        let mut fields = Map::new();
        row.write(FpsTotals::default(), &mut fields, "");
        assert_eq!(fields["fps_source"], "submitted");
        assert_eq!(fields["fps"], 78.9);
    }

    #[test]
    fn a_sustained_stutter_reports_one_event_that_describes_the_whole_burst() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        report_fps(true);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let frame = |ms| {
            clock.advance(Duration::from_millis(ms));
            cadence.submit(
                Some(Duration::from_millis(10)),
                Some(FrameActivity::Animation),
                Duration::ZERO,
                None,
            );
        };
        let mut reported = Vec::new();
        let mut run = |ms| {
            frame(ms);
            reported.extend(take_fps_events(0));
        };
        run(0);
        for round in 0..20 {
            run(if round == 7 { 40 } else { 20 });
            if round < 19 {
                run(10);
            }
        }
        for _ in 0..3 {
            run(10);
        }
        assert_eq!(reported.len(), 1);
        let (name, fields) = &reported[0];
        assert_eq!(*name, FPS_EVENT);
        assert_eq!(fields.get("burst_missed"), Some(&json!(22)));
        assert_eq!(fields.get("burst_frames"), Some(&json!(39)));
        assert_eq!(fields.get("burst_worst_gap_us"), Some(&json!(40_000)));
        assert_eq!(fields["frame_gap_us"], 20_000);
        assert_eq!(fields["fps"], 50.0);
        assert_eq!(fields["missed_refreshes"], 1);
        let row = fps_totals()[FrameSlot::Main as usize].total;
        assert_eq!((row.intervals, row.missed, row.dips), (42, 22, 1));
    }

    #[test]
    fn a_burst_is_held_until_it_ends_and_ending_demand_reports_what_it_had() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        report_fps(true);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let frame = |ms| {
            clock.advance(Duration::from_millis(ms));
            cadence.submit(
                Some(Duration::from_millis(10)),
                Some(FrameActivity::Animation),
                Duration::ZERO,
                None,
            );
        };
        for ms in [0, 20, 10, 30, 10, 10] {
            frame(ms);
            assert!(take_fps_events(0).is_empty());
        }
        cadence.end_demand();
        let events = take_fps_events(0);
        assert_eq!(events.len(), 1);
        let fields = &events[0].1;
        assert_eq!(fields.get("burst_frames"), Some(&json!(3)));
        assert_eq!(fields.get("burst_missed"), Some(&json!(3)));
        assert_eq!(fields.get("burst_worst_gap_us"), Some(&json!(30_000)));
        assert_eq!(fields["frame_gap_us"], 20_000);
        cadence.end_demand();
        assert!(take_fps_events(0).is_empty());
        frame(10);
        frame(20);
        cadence.end_demand();
        let events = take_fps_events(0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1.get("burst_frames"), Some(&json!(1)));
        assert_eq!(events[0].1.get("burst_missed"), Some(&json!(1)));
        let row = fps_totals()[FrameSlot::Main as usize].total;
        assert_eq!((row.intervals, row.missed, row.dips), (6, 4, 2));
    }

    #[test]
    fn a_burst_that_began_before_a_consent_change_is_never_reported() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        let mut reporter = Telemetry::new(clock.now());
        let mut tick = |epoch| reporter.tick(Some(epoch), clock.now(), TELEMETRY_INTERVAL);
        assert!(tick("a").is_empty());
        let cadence = FrameCadence::new(FrameSlot::Main);
        let frame = |ms| {
            clock.advance(Duration::from_millis(ms));
            cadence.submit(
                Some(Duration::from_millis(10)),
                Some(FrameActivity::Animation),
                Duration::ZERO,
                None,
            );
        };
        frame(0);
        frame(20);
        frame(20);
        assert!(tick("a").is_empty());
        assert!(tick("b").is_empty());
        for ms in [20, 10, 10, 10] {
            frame(ms);
        }
        assert!(tick("b").is_empty());
        frame(20);
        frame(10);
        cadence.end_demand();
        let events = tick("b");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1.get("burst_frames"), Some(&json!(1)));
        assert_eq!(events[0].1.get("burst_missed"), Some(&json!(1)));
        let row = fps_totals()[FrameSlot::Main as usize].total;
        assert_eq!((row.intervals, row.missed, row.dips), (7, 3, 2));
    }

    #[test]
    fn a_burst_is_dropped_when_reporting_stops_and_sent_when_its_window_goes_away() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        report_fps(true);
        let open = || {
            let cadence = FrameCadence::new(FrameSlot::Main);
            for ms in [0, 20, 20] {
                clock.advance(Duration::from_millis(ms));
                cadence.submit(
                    Some(Duration::from_millis(10)),
                    Some(FrameActivity::Animation),
                    Duration::ZERO,
                    None,
                );
            }
            cadence
        };
        let cadence = open();
        report_fps(false);
        cadence.end_demand();
        report_fps(true);
        assert!(take_fps_events(0).is_empty());
        drop(open());
        let events = take_fps_events(0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1.get("burst_frames"), Some(&json!(2)));
        assert_eq!(events[0].1.get("burst_missed"), Some(&json!(2)));
    }

    #[test]
    fn a_burst_worst_gap_includes_the_clean_intervals_between_its_misses() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        report_fps(true);
        let cadence = FrameCadence::new(FrameSlot::Main);
        for ms in [0, 16, 18, 11, 10, 10, 10] {
            clock.advance(Duration::from_millis(ms));
            cadence.submit(
                Some(Duration::from_millis(10)),
                Some(FrameActivity::Animation),
                Duration::ZERO,
                None,
            );
        }
        let events = take_fps_events(0);
        assert_eq!(events.len(), 1);
        let fields = &events[0].1;
        assert_eq!(fields["frame_gap_us"], 16_000);
        assert_eq!(fields.get("burst_frames"), Some(&json!(3)));
        assert_eq!(fields.get("burst_missed"), Some(&json!(2)));
        assert_eq!(fields.get("burst_worst_gap_us"), Some(&json!(18_000)));
        let row = fps_totals()[FrameSlot::Main as usize].total;
        assert_eq!((row.missed, row.dips), (2, 1));
    }

    #[test]
    fn presentations_still_in_flight_when_demand_ends_report_one_burst_once_they_land() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        report_fps(true);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let budget = Duration::from_millis(10);
        let submit = |id| {
            clock.advance(budget);
            cadence.submit(
                Some(budget),
                Some(FrameActivity::Animation),
                Duration::ZERO,
                Some(id),
            )
        };
        submit(1);
        cadence.displayed(1, budget);
        submit(2);
        submit(3);
        submit(4);
        cadence.end_demand();
        assert!(take_fps_events(0).is_empty());
        cadence.displayed(2, budget * 3);
        assert!(take_fps_events(0).is_empty());
        cadence.displayed(3, budget * 5);
        assert!(take_fps_events(0).is_empty());
        cadence.displayed(4, budget * 6);
        let events = take_fps_events(0);
        assert_eq!(events.len(), 1);
        let fields = &events[0].1;
        assert_eq!(fields["fps_source"], "displayed");
        assert_eq!(fields.get("burst_frames"), Some(&json!(2)));
        assert_eq!(fields.get("burst_missed"), Some(&json!(2)));
        assert_eq!(fields.get("burst_worst_gap_us"), Some(&json!(20_000)));
        cadence.end_demand();
        drop(cadence);
        assert!(take_fps_events(0).is_empty());
        let row = fps_totals()[FrameSlot::Main as usize].total;
        assert_eq!((row.intervals, row.missed, row.dips), (3, 2, 1));
    }

    #[test]
    fn a_burst_ends_where_the_frames_stop_being_measured_on_the_display() {
        let _guard = crate::tests::GLOBALS
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        record::reset_for_tests();
        let clock = record::freeze_clock(1_000_000);
        report_fps(true);
        let cadence = FrameCadence::new(FrameSlot::Main);
        let budget = Duration::from_millis(10);
        let frame = |ms, drawable: Option<(usize, u32)>| {
            clock.advance(Duration::from_millis(ms));
            cadence.submit(
                Some(budget),
                Some(FrameActivity::Animation),
                Duration::ZERO,
                drawable.map(|(id, _)| id),
            );
            if let Some((id, shown)) = drawable {
                cadence.displayed(id, budget * shown);
            }
        };
        frame(10, Some((1, 1)));
        frame(20, Some((2, 3)));
        assert!(take_fps_events(0).is_empty());
        frame(30, None);
        let events = take_fps_events(0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1["fps_source"], "displayed");
        assert_eq!(events[0].1.get("burst_frames"), Some(&json!(1)));
        assert_eq!(events[0].1.get("burst_missed"), Some(&json!(1)));
        assert_eq!(events[0].1.get("burst_worst_gap_us"), Some(&json!(20_000)));
        for _ in 0..3 {
            frame(10, None);
        }
        let events = take_fps_events(0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1["fps_source"], "submitted");
        assert_eq!(events[0].1.get("burst_frames"), Some(&json!(1)));
        assert_eq!(events[0].1.get("burst_missed"), Some(&json!(2)));
        assert_eq!(events[0].1.get("burst_worst_gap_us"), Some(&json!(30_000)));
    }
}
