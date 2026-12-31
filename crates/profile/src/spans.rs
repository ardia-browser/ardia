use std::sync::atomic::{
    AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
    fence,
};
use std::time::Duration;

use crate::hist::{Histogram, Snapshot};
use crate::names::Span;

pub(crate) struct SpanStats {
    all: Histogram,
    main_count: AtomicU64,
    main_sum_us: AtomicU64,
    main_max_us: AtomicU64,
    background_count: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadWork {
    pub main_count: u64,
    pub main_sum_us: u64,
    pub main_max_us: u64,
    pub background_count: u64,
}

impl SpanStats {
    pub(crate) const fn new() -> Self {
        Self {
            all: Histogram::new(),
            main_count: AtomicU64::new(0),
            main_sum_us: AtomicU64::new(0),
            main_max_us: AtomicU64::new(0),
            background_count: AtomicU64::new(0),
        }
    }

    #[inline]
    pub(crate) fn record(&self, span: Span, awake: Duration, on_main: bool) {
        let us = u64::try_from(awake.as_micros()).unwrap_or(u64::MAX);
        if on_main && !span.measures_a_wait() {
            self.main_count.fetch_add(1, Relaxed);
            self.main_sum_us.fetch_add(us, Relaxed);
            self.main_max_us.fetch_max(us, Relaxed);
        } else {
            self.background_count.fetch_add(1, Relaxed);
        }
        fence(Release);
        self.all.record_us(us);
    }

    pub(crate) fn read(&self) -> (Snapshot, ThreadWork) {
        let all = self.all.snapshot();
        fence(Acquire);
        let work = ThreadWork {
            main_count: self.main_count.load(Relaxed),
            main_sum_us: self.main_sum_us.load(Relaxed),
            main_max_us: self.main_max_us.load(Relaxed),
            background_count: self.background_count.load(Relaxed),
        };
        (all, work)
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Snapshot {
        self.all.snapshot()
    }

    #[cfg(test)]
    pub(crate) fn count(&self) -> u64 {
        self.all.count()
    }

    #[cfg(test)]
    pub(crate) fn reset(&self) {
        self.all.reset();
        self.main_count.store(0, Relaxed);
        self.main_sum_us.store(0, Relaxed);
        self.main_max_us.store(0, Relaxed);
        self.background_count.store(0, Relaxed);
    }
}

impl Span {
    pub const fn measures_a_wait(self) -> bool {
        matches!(
            self,
            Span::EngineReply
                | Span::WebkitReply
                | Span::SettingsQuery
                | Span::FirstFrameMain
                | Span::FirstFrameSettings
                | Span::FirstFrameOnboarding
                | Span::FirstFrameLittle
        )
    }

    pub const fn thread_label(self, samples: u64, work: &ThreadWork) -> &'static str {
        if samples == 0 {
            "none"
        } else if self.measures_a_wait() {
            "wait"
        } else if work.main_count == 0 {
            "background"
        } else if work.background_count == 0 {
            "main"
        } else {
            "mixed"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_report_taken_while_a_span_ends_never_names_a_thread_it_did_not_run_on() {
        for (on_main, thread) in [(true, "main"), (false, "background")] {
            let stats = SpanStats::new();
            let stop = AtomicBool::new(false);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    while !stop.load(Relaxed) {
                        stats.record(Span::OmniboxQuery, Duration::from_micros(3), on_main);
                    }
                });
                let mut wrong = 0;
                for _ in 0..100_000 {
                    let (all, work) = stats.read();
                    let label = Span::OmniboxQuery.thread_label(all.count, &work);
                    let counted = work.main_count + work.background_count >= all.count;
                    wrong += u32::from(!counted || (all.count > 0 && label != thread));
                }
                stop.store(true, Relaxed);
                assert_eq!(wrong, 0, "{thread}");
            });
        }
    }
}
