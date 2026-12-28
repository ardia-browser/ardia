use gpui::{PinchEvent, TouchPhase};

pub const PINCH_OPEN_AT: f32 = 0.3;
pub const PINCH_CLOSE_AT: f32 = -0.25;
pub const SPREAD_TO_TAB: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinchOutcome {
    Open,
    Close,
    Stay,
}

pub fn pinch_outcome(magnification: f32) -> PinchOutcome {
    if magnification >= PINCH_OPEN_AT {
        PinchOutcome::Open
    } else if magnification <= PINCH_CLOSE_AT {
        PinchOutcome::Close
    } else {
        PinchOutcome::Stay
    }
}

fn unit(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

pub fn pinch_scale(magnification: f32, smallest: f32, largest: f32) -> f32 {
    if magnification >= 0.0 {
        1.0 + (largest - 1.0) * unit(magnification / SPREAD_TO_TAB)
    } else {
        smallest.max(1.0 + magnification)
    }
}

pub trait PinchMotion {
    fn reduce(&self) -> bool;
    fn idle(&self) -> bool;
    fn begin(&mut self);
    fn follow(&mut self, magnification: f32);
    fn settle(&mut self);
    fn open(&mut self);
    fn close(&mut self);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinchScale(f64);

impl Default for PinchScale {
    fn default() -> Self {
        PinchScale(1.0)
    }
}

impl PinchScale {
    const SMALLEST: f64 = 0.01;
    const LARGEST: f64 = 100.0;

    pub fn step(&mut self, delta: f32) {
        if delta.is_finite() {
            self.0 = (self.0 * (1.0 + f64::from(delta))).clamp(Self::SMALLEST, Self::LARGEST);
        }
    }

    pub fn magnification(self) -> f64 {
        self.0 - 1.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PinchTracker {
    scale: PinchScale,
}

impl PinchTracker {
    pub fn magnification(&self) -> f32 {
        self.scale.magnification() as f32
    }

    pub fn step(&mut self, event: &PinchEvent, motion: &mut impl PinchMotion) {
        if event.phase == TouchPhase::Started {
            self.scale = PinchScale::default();
        }
        self.scale.step(event.delta);
        pinch_step(motion, event.phase, self.magnification());
        if matches!(event.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.scale = PinchScale::default();
        }
    }
}

pub fn pinch_step(motion: &mut impl PinchMotion, phase: TouchPhase, magnification: f32) {
    if motion.idle() {
        return;
    }
    if phase == TouchPhase::Started && !motion.reduce() {
        motion.begin();
    }
    if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
        let outcome = if phase == TouchPhase::Ended {
            pinch_outcome(magnification)
        } else {
            PinchOutcome::Stay
        };
        match outcome {
            PinchOutcome::Close => motion.close(),
            PinchOutcome::Open => motion.open(),
            PinchOutcome::Stay => {
                if !motion.reduce() {
                    motion.settle();
                }
            }
        }
        return;
    }
    if !motion.reduce() {
        motion.follow(magnification);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log {
        reduce: bool,
        idle: bool,
        calls: Vec<String>,
    }

    impl PinchMotion for Log {
        fn reduce(&self) -> bool {
            self.reduce
        }
        fn idle(&self) -> bool {
            self.idle
        }
        fn begin(&mut self) {
            self.calls.push("begin".into());
        }
        fn follow(&mut self, magnification: f32) {
            self.calls.push(format!("follow {magnification:.2}"));
        }
        fn settle(&mut self) {
            self.calls.push("settle".into());
        }
        fn open(&mut self) {
            self.calls.push("open".into());
        }
        fn close(&mut self) {
            self.calls.push("close".into());
        }
    }

    #[test]
    fn outcomes_use_the_old_thresholds() {
        assert_eq!(pinch_outcome(0.3), PinchOutcome::Open);
        assert_eq!(pinch_outcome(-0.25), PinchOutcome::Close);
        assert_eq!(pinch_outcome(0.1), PinchOutcome::Stay);
    }

    #[test]
    fn scale_matches_the_old_curve() {
        assert!((pinch_scale(0.4, 0.5, 1.2) - 1.2).abs() < 1e-5);
        assert_eq!(pinch_scale(-0.8, 0.5, 1.2), 0.5);
    }

    fn outcome(scales: &[f32]) -> String {
        let mut log = Log::default();
        let mut tracker = PinchTracker::default();
        let mut send = |phase, delta| {
            let event = PinchEvent {
                delta,
                phase,
                ..PinchEvent::default()
            };
            tracker.step(&event, &mut log);
        };
        send(TouchPhase::Started, 0.0);
        let mut previous = 1.0;
        for &scale in scales {
            send(TouchPhase::Moved, scale / previous - 1.0);
            previous = scale;
        }
        send(TouchPhase::Ended, 0.0);
        log.calls.pop().unwrap()
    }

    #[test]
    fn a_pinch_that_returns_to_where_it_began_neither_opens_nor_closes() {
        for turn in [0.5, 0.8, 1.2, 1.5, 3.0] {
            assert_eq!(outcome(&[turn, 1.0]), "settle", "{turn}");
            let mut scale = PinchScale::default();
            scale.step(turn - 1.0);
            scale.step(1.0 / turn - 1.0);
            assert!(scale.magnification().abs() < 1e-6, "{turn}: {scale:?}");
        }
        let mut there_and_back: Vec<f32> = (1..=25).map(|step| 1.0 - step as f32 / 50.0).collect();
        there_and_back.extend((0..25).rev().map(|step| 1.0 - step as f32 / 50.0));
        assert_eq!(outcome(&there_and_back), "settle");
    }

    #[test]
    fn a_pinch_opens_and_closes_at_the_same_scale_in_any_number_of_steps() {
        for steps in [1, 2, 10, 100] {
            let ending_at = |end: f32| {
                let scales: Vec<f32> = (1..=steps)
                    .map(|step| 1.0 + (end - 1.0) * step as f32 / steps as f32)
                    .collect();
                outcome(&scales)
            };
            assert_eq!(ending_at(1.301), "open", "{steps}");
            assert_eq!(ending_at(1.299), "settle", "{steps}");
            assert_eq!(ending_at(0.749), "close", "{steps}");
            assert_eq!(ending_at(0.751), "settle", "{steps}");
        }
    }

    #[test]
    fn no_step_leaves_a_scale_later_steps_cannot_move() {
        for broken in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut scale = PinchScale::default();
            scale.step(0.5);
            scale.step(broken);
            assert_eq!(scale.magnification(), 0.5, "{broken}");
        }
        for collapsing in [-1.0, -1.5, f32::MIN] {
            let mut scale = PinchScale::default();
            scale.step(collapsing);
            scale.step(collapsing);
            assert_eq!(scale, PinchScale(PinchScale::SMALLEST), "{collapsing}");
            scale.step(1.0);
            assert_eq!(
                scale,
                PinchScale(PinchScale::SMALLEST * 2.0),
                "{collapsing}"
            );
        }
        let mut scale = PinchScale::default();
        scale.step(f32::MAX);
        scale.step(f32::MAX);
        scale.step(-0.5);
        assert_eq!(scale, PinchScale(PinchScale::LARGEST / 2.0));
    }

    #[test]
    fn every_reachable_pinch_keeps_a_usable_scale_and_ends_by_its_thresholds() {
        const PHASES: [TouchPhase; 4] = [
            TouchPhase::Started,
            TouchPhase::Moved,
            TouchPhase::Ended,
            TouchPhase::Cancelled,
        ];
        const DELTAS: [f32; 10] = [
            f32::MIN,
            -1.5,
            -1.0,
            -0.5,
            0.0,
            1.0,
            f32::MAX,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        let step = |mut tracker: PinchTracker, phase, delta, reduce, idle| {
            let mut log = Log {
                reduce,
                idle,
                ..Log::default()
            };
            let event = PinchEvent {
                delta,
                phase,
                ..PinchEvent::default()
            };
            tracker.step(&event, &mut log);
            (tracker, log.calls)
        };
        let start = PinchTracker::default();
        let mut seen = std::collections::HashSet::from([start.scale.0.to_bits()]);
        let mut waiting = vec![start];
        while let Some(before) = waiting.pop() {
            for (phase, delta) in PHASES.into_iter().flat_map(|p| DELTAS.map(|d| (p, d))) {
                let case = format!("{before:?} {phase:?} {delta}");
                let (after, calls) = step(before, phase, delta, false, false);
                let scale = after.scale.0;
                assert!((0.01..=100.0).contains(&scale), "{case}: {scale}");
                let mut reached = if phase == TouchPhase::Started {
                    start.scale
                } else {
                    before.scale
                };
                let from = reached.0;
                reached.step(delta);
                if !delta.is_finite() {
                    assert_eq!(reached.0, from, "{case}");
                }
                let magnification = reached.magnification();
                let outcome = if magnification >= 0.3 {
                    "open"
                } else if magnification <= -0.25 {
                    "close"
                } else {
                    "settle"
                };
                let follow = format!("follow {:.2}", magnification as f32);
                let (kept, expected) = match phase {
                    TouchPhase::Started => (reached, vec!["begin", &follow]),
                    TouchPhase::Moved => (reached, vec![follow.as_str()]),
                    TouchPhase::Ended => (start.scale, vec![outcome]),
                    TouchPhase::Cancelled => (start.scale, vec!["settle"]),
                };
                assert_eq!(after.scale, kept, "{case}");
                assert_eq!(calls, expected, "{case}");
                let commits = phase == TouchPhase::Ended && outcome != "settle";
                let reduced = if commits { vec![outcome] } else { vec![] };
                assert_eq!(
                    step(before, phase, delta, true, false),
                    (after, reduced.into_iter().map(String::from).collect()),
                    "{case}"
                );
                assert_eq!(
                    step(before, phase, delta, false, true),
                    (after, vec![]),
                    "{case}"
                );
                if seen.insert(scale.to_bits()) {
                    waiting.push(after);
                }
            }
            assert!(seen.len() < 200, "the search never ends");
        }
        assert!(seen.len() > 30, "{}", seen.len());
    }

    #[test]
    fn every_pinch_retraced_step_by_step_ends_where_it_began() {
        const FACTORS: [f32; 6] = [0.5, 0.8, 0.95, 1.05, 1.25, 2.0];
        let mut paths = vec![vec![]];
        for _ in 0..5 {
            let longer: Vec<Vec<f32>> = paths
                .iter()
                .flat_map(|path| FACTORS.map(|factor| [path.as_slice(), &[factor]].concat()))
                .collect();
            for path in &longer {
                let mut scales = vec![1.0];
                for factor in path {
                    scales.push(scales[scales.len() - 1] * factor);
                }
                let back = scales.iter().rev().skip(1).copied();
                let there_and_back: Vec<f32> = scales.iter().copied().chain(back).collect();
                let mut scale = PinchScale::default();
                for pair in there_and_back.windows(2) {
                    scale.step(pair[1] / pair[0] - 1.0);
                }
                assert!(scale.magnification().abs() < 1e-5, "{path:?}: {scale:?}");
                assert_eq!(outcome(&there_and_back), "settle", "{path:?}");
            }
            paths = longer;
        }
    }

    #[test]
    fn a_step_follows_then_settles_or_commits() {
        let mut log = Log::default();
        pinch_step(&mut log, TouchPhase::Started, 0.0);
        pinch_step(&mut log, TouchPhase::Moved, 0.1);
        pinch_step(&mut log, TouchPhase::Ended, 0.1);
        assert_eq!(log.calls, ["begin", "follow 0.00", "follow 0.10", "settle"]);
        let mut log = Log::default();
        pinch_step(&mut log, TouchPhase::Ended, 0.5);
        pinch_step(&mut log, TouchPhase::Cancelled, -0.5);
        assert_eq!(log.calls, ["open", "settle"]);
        let mut reduced = Log {
            reduce: true,
            ..Log::default()
        };
        pinch_step(&mut reduced, TouchPhase::Started, 0.0);
        pinch_step(&mut reduced, TouchPhase::Ended, -0.3);
        assert_eq!(reduced.calls, ["close"]);
        let mut idle = Log {
            idle: true,
            ..Log::default()
        };
        pinch_step(&mut idle, TouchPhase::Ended, 0.5);
        assert!(idle.calls.is_empty());
    }
}
