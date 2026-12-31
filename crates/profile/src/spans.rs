use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use crate::hist::{Histogram, Snapshot};
use crate::names::Span;

pub(crate) struct SpanStats {
    all: Histogram,
    main_count: AtomicU64,
    main_sum_us: AtomicU64,
    main_max_us: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MainWork {
    pub count: u64,
    pub sum_us: u64,
    pub max_us: u64,
}

impl SpanStats {
    pub(crate) const fn new() -> Self {
        Self {
            all: Histogram::new(),
            main_count: AtomicU64::new(0),
            main_sum_us: AtomicU64::new(0),
            main_max_us: AtomicU64::new(0),
        }
    }

    #[inline]
    pub(crate) fn record(&self, span: Span, awake: Duration, on_main: bool) {
        let us = u64::try_from(awake.as_micros()).unwrap_or(u64::MAX);
        self.all.record_us(us);
        if on_main && !span.measures_a_wait() {
            self.main_count.fetch_add(1, Relaxed);
            self.main_sum_us.fetch_add(us, Relaxed);
            self.main_max_us.fetch_max(us, Relaxed);
        }
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        self.all.snapshot()
    }

    pub(crate) fn main_work(&self) -> MainWork {
        MainWork {
            count: self.main_count.load(Relaxed),
            sum_us: self.main_sum_us.load(Relaxed),
            max_us: self.main_max_us.load(Relaxed),
        }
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

    pub const fn thread_label(self, samples: u64, on_main: u64) -> &'static str {
        if samples == 0 {
            "none"
        } else if self.measures_a_wait() {
            "wait"
        } else if on_main == 0 {
            "background"
        } else if on_main < samples {
            "mixed"
        } else {
            "main"
        }
    }
}
