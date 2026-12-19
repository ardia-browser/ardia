use std::time::{Duration, Instant};

use super::{
    CROSS_INTENT, LINE_CROSS_INTENT, START_DOMINANCE, TOUCHPAD_LINE_THRESHOLD,
    TOUCHPAD_PIXEL_THRESHOLD, WHEEL_BURST, WHEEL_COOLDOWN,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum WheelUnit {
    #[default]
    Pixels,
    Lines,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WheelBurst {
    sum: f32,
    cross: f32,
    unit: WheelUnit,
    last: Option<Instant>,
    trigger: Option<Instant>,
    hold_until_quiet: Option<Duration>,
    held: bool,
}

impl WheelBurst {
    pub fn held_until_quiet(quiet: Duration) -> Self {
        WheelBurst {
            hold_until_quiet: Some(quiet),
            ..WheelBurst::default()
        }
    }

    fn holding(&mut self, now: Instant) -> bool {
        let Some(quiet) = self.hold_until_quiet.filter(|_| self.held) else {
            return false;
        };
        let streaming = self
            .last
            .is_some_and(|at| now.saturating_duration_since(at) <= quiet);
        if streaming {
            self.last = Some(now);
        } else {
            self.held = false;
            self.sum = 0.0;
            self.cross = 0.0;
        }
        streaming
    }

    pub fn read_axis(
        &mut self,
        along: f32,
        across: f32,
        lines: bool,
        pixel_threshold: f32,
        now: Instant,
        accept: impl FnOnce(i32) -> bool,
    ) -> Option<i32> {
        if !along.is_finite() || !across.is_finite() {
            return None;
        }
        let Some(quiet) = self.hold_until_quiet else {
            if along.abs() <= across.abs() * START_DOMINANCE {
                return None;
            }
            return if lines {
                self.read_line_toward(along, now, accept)
            } else {
                self.read_toward(along, pixel_threshold, now, accept)
            };
        };
        if self.holding(now) || self.cooling(now) {
            return None;
        }
        let unit = if lines {
            WheelUnit::Lines
        } else {
            WheelUnit::Pixels
        };
        if self
            .last
            .is_none_or(|at| now.saturating_duration_since(at) > quiet)
            || self.unit != unit
        {
            self.sum = 0.0;
            self.cross = 0.0;
            self.unit = unit;
        }
        self.last = Some(now);
        self.cross += across.abs();
        self.sum += along;
        let (threshold, cross_lock) = if lines {
            (TOUCHPAD_LINE_THRESHOLD, LINE_CROSS_INTENT)
        } else {
            (TOUCHPAD_PIXEL_THRESHOLD, CROSS_INTENT)
        };
        if self.cross >= cross_lock && self.sum.abs() <= self.cross * START_DOMINANCE {
            self.sum = 0.0;
            self.cross = 0.0;
            self.held = true;
            return None;
        }
        if self.sum.abs() <= threshold || self.sum.abs() <= self.cross * START_DOMINANCE {
            return None;
        }
        let step = if self.sum > 0.0 { -1 } else { 1 };
        self.sum = 0.0;
        self.cross = 0.0;
        self.trigger = Some(now);
        if !accept(step) {
            return None;
        }
        self.held = true;
        Some(step)
    }

    pub fn read(&mut self, delta: f32, threshold: f32, now: Instant) -> Option<i32> {
        self.read_toward(delta, threshold, now, |_| true)
    }

    pub fn read_toward(
        &mut self,
        delta: f32,
        threshold: f32,
        now: Instant,
        accept: impl FnOnce(i32) -> bool,
    ) -> Option<i32> {
        if self.holding(now) {
            return None;
        }
        if self
            .trigger
            .is_some_and(|at| now.saturating_duration_since(at) <= WHEEL_COOLDOWN)
        {
            return None;
        }
        if self
            .last
            .is_none_or(|at| now.saturating_duration_since(at) > WHEEL_BURST)
        {
            self.sum = 0.0;
        }
        self.last = Some(now);
        self.sum += delta;
        if self.sum.abs() <= threshold {
            return None;
        }
        let step = if self.sum > 0.0 { -1 } else { 1 };
        self.sum = 0.0;
        self.trigger = Some(now);
        if !accept(step) {
            return None;
        }
        self.held = self.hold_until_quiet.is_some();
        Some(step)
    }

    pub fn read_line(&mut self, delta: f32, now: Instant) -> Option<i32> {
        self.read_line_toward(delta, now, |_| true)
    }

    pub fn read_line_toward(
        &mut self,
        delta: f32,
        now: Instant,
        accept: impl FnOnce(i32) -> bool,
    ) -> Option<i32> {
        self.sum = 0.0;
        self.read_toward(delta, 0.0, now, accept)
    }

    pub fn cooling(&self, now: Instant) -> bool {
        self.trigger
            .is_some_and(|at| now.saturating_duration_since(at) <= WHEEL_COOLDOWN)
    }
}
