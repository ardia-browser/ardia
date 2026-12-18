use std::time::{Duration, Instant};

use ardia_state::chrome_motion::{ChromeMotion, SpringSpec};
use ardia_theme::motion::{
    ARC_DOCK_MS, ARC_PEEK_OUT_MS, CubicBezier, PEEK_IN_MS, Spring, ease_in_out_cubic,
    ease_out_cubic,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    EaseOut,
    EaseInOut,
    EaseInQuad,
    EaseInOutQuad,
    DockSlide,
    Linear,
    Spring {
        response_ms: u16,
        damping_permille: u16,
    },
}

pub const SPRING_SETTLE_EPSILON: f64 = 1e-3;

pub const DOCK_SLIDE_MS: u64 = 200;
pub const PEEK_IN: Duration = Duration::from_millis(PEEK_IN_MS);
pub const ARC_PEEK_OUT: Duration = Duration::from_millis(ARC_PEEK_OUT_MS);

pub fn peek_move(wanted: bool, arc: bool) -> (Duration, Curve) {
    if wanted || !arc {
        (PEEK_IN, Curve::EaseOut)
    } else {
        (ARC_PEEK_OUT, Curve::EaseInOut)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockMove {
    Jump,
    ArcDock,
    Slide,
}

pub fn dock_move(open: bool, animated: bool, arc: bool, peek_out: bool) -> DockMove {
    if !animated || (arc && open && peek_out) {
        DockMove::Jump
    } else if arc {
        DockMove::ArcDock
    } else {
        DockMove::Slide
    }
}

pub fn dock_timing(dock: DockMove, open: bool, motion: &ChromeMotion) -> (Duration, Curve) {
    let spring = if open {
        motion.sidebar_show
    } else {
        motion.sidebar_hide
    };
    match (dock, spring) {
        (DockMove::Jump, _) => (Duration::ZERO, Curve::Linear),
        (_, Some(spec)) => spring_motion(spec),
        (DockMove::ArcDock, None) => (Duration::from_millis(ARC_DOCK_MS), Curve::EaseOut),
        (DockMove::Slide, None) => (Duration::from_millis(DOCK_SLIDE_MS), Curve::DockSlide),
    }
}

pub fn peek_timing(
    wanted: bool,
    sidebar_field: bool,
    reduce: bool,
    motion: &ChromeMotion,
) -> (Duration, Curve) {
    let spring = if wanted {
        motion.peek_in
    } else {
        motion.peek_out
    };
    let (duration, curve) = match spring {
        Some(spec) => spring_motion(spec),
        None if wanted || !sidebar_field => (Duration::from_millis(PEEK_IN_MS), Curve::EaseOut),
        None => (Duration::from_millis(ARC_PEEK_OUT_MS), Curve::EaseInOut),
    };
    (if reduce { Duration::ZERO } else { duration }, curve)
}

pub fn spring_motion(spec: SpringSpec) -> (Duration, Curve) {
    let curve = Curve::Spring {
        response_ms: whole(spec.response * 1000.0),
        damping_permille: whole(spec.damping * 1000.0),
    };
    let settle = curve.settle_seconds().unwrap_or(0.0);
    (Duration::from_secs_f64(settle), curve)
}

fn whole(value: f64) -> u16 {
    if value.is_finite() {
        value.round().clamp(0.0, f64::from(u16::MAX)) as u16
    } else {
        0
    }
}

impl Curve {
    fn spring(self) -> Option<Spring> {
        match self {
            Curve::Spring {
                response_ms,
                damping_permille,
            } => Some(Spring::new(
                f64::from(response_ms.max(1)) / 1000.0,
                f64::from(damping_permille) / 1000.0,
            )),
            _ => None,
        }
    }

    fn settle_seconds(self) -> Option<f64> {
        self.spring().map(arrival_seconds)
    }

    pub fn apply(self, t: f32) -> f32 {
        self.apply_settled(t, self.settle_seconds().unwrap_or(0.0))
    }

    fn apply_settled(self, t: f32, settle: f64) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::EaseOut => ease_out_cubic(f64::from(t)) as f32,
            Curve::EaseInOut => ease_in_out_cubic(f64::from(t)) as f32,
            Curve::EaseInQuad => t * t,
            Curve::EaseInOutQuad => {
                if t < 0.5 {
                    2.0 * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
                }
            }
            Curve::DockSlide => CubicBezier::EASE_IN_OUT.ease(f64::from(t)) as f32,
            Curve::Linear => t,
            Curve::Spring { .. } => match self.spring() {
                Some(spring) if t < 1.0 => spring_progress(spring, f64::from(t) * settle),
                _ => 1.0,
            },
        }
    }
}

fn first_arrival(spring: Spring) -> Option<f64> {
    let ratio = spring.damping_ratio.max(0.0);
    (ratio < 1.0).then(|| {
        let damped = spring.angular_frequency() * (1.0 - ratio * ratio).sqrt();
        (std::f64::consts::PI - ratio.acos()) / damped
    })
}

fn arrival_seconds(spring: Spring) -> f64 {
    let settled = spring.settling_time(SPRING_SETTLE_EPSILON);
    first_arrival(spring).map_or(settled, |arrival| arrival.min(settled))
}

fn spring_progress(spring: Spring, seconds: f64) -> f32 {
    if first_arrival(spring).is_some_and(|arrival| seconds >= arrival) {
        return 1.0;
    }
    spring.value(seconds, 0.0).clamp(0.0, 1.0) as f32
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    from: f32,
    to: f32,
    start: Option<Instant>,
    duration: Duration,
    curve: Curve,
    settle: f64,
}

impl Motion {
    pub const fn rest(value: f32) -> Self {
        Motion {
            from: value,
            to: value,
            start: None,
            duration: Duration::ZERO,
            curve: Curve::Linear,
            settle: 0.0,
        }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn value(&self, now: Instant) -> f32 {
        let Some(start) = self.start else {
            return self.to;
        };
        if self.duration.is_zero() {
            return self.to;
        }
        let elapsed = now.saturating_duration_since(start).as_secs_f32();
        let t = (elapsed / self.duration.as_secs_f32()).min(1.0);
        self.from + (self.to - self.from) * self.curve.apply_settled(t, self.settle)
    }

    pub fn ends_at(&self) -> Option<Instant> {
        self.start.map(|start| start + self.duration)
    }

    pub fn running(&self, now: Instant) -> bool {
        self.start
            .is_some_and(|start| now.saturating_duration_since(start) < self.duration)
    }

    pub fn go(&mut self, to: f32, duration: Duration, curve: Curve, now: Instant) {
        if (self.to - to).abs() < f32::EPSILON && !self.running(now) {
            self.snap(to);
            return;
        }
        let from = self.value(now);
        *self = Motion {
            from,
            to,
            start: (!duration.is_zero()).then_some(now),
            duration,
            curve,
            settle: curve.settle_seconds().unwrap_or(0.0),
        };
    }

    pub fn snap(&mut self, value: f32) {
        *self = Motion::rest(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motions_run_from_where_they_are_to_their_target_without_overshoot() {
        let start = Instant::now();
        let mut peek = Motion::rest(0.0);
        peek.go(1.0, Duration::from_millis(150), Curve::EaseOut, start);
        assert_eq!(peek.value(start), 0.0);
        let mid = peek.value(start + Duration::from_millis(75));
        assert!(mid > 0.5 && mid < 1.0);
        assert_eq!(peek.value(start + Duration::from_millis(150)), 1.0);
        assert!(peek.running(start + Duration::from_millis(10)));
        assert!(!peek.running(start + Duration::from_millis(200)));
        let samples: Vec<f32> = (0..=30)
            .map(|step| peek.value(start + Duration::from_millis(step * 5)))
            .collect();
        assert!(samples.windows(2).all(|pair| pair[1] >= pair[0]));
        assert!(samples.iter().all(|value| *value <= 1.0));
        peek.go(
            0.0,
            Duration::from_millis(150),
            Curve::EaseInOut,
            start + Duration::from_millis(75),
        );
        assert!((peek.value(start + Duration::from_millis(75)) - mid).abs() < 1e-5);
        peek.snap(1.0);
        assert_eq!(peek.target(), 1.0);
        assert!(!peek.running(start));
    }

    #[test]
    fn quad_curves_match_react_natives_easings() {
        assert_eq!(Curve::EaseInQuad.apply(0.5), 0.25);
        assert_eq!(Curve::EaseInOutQuad.apply(0.25), 0.125);
        assert_eq!(Curve::EaseInOutQuad.apply(0.75), 0.875);
        assert_eq!(Curve::EaseInOutQuad.apply(1.0), 1.0);
    }

    #[test]
    fn arc_uses_the_same_move_in_both_directions_and_jumps_from_a_peek() {
        assert_eq!(dock_move(true, false, false, false), DockMove::Jump);
        assert_eq!(dock_move(true, true, true, true), DockMove::Jump);
        assert_eq!(dock_move(false, true, true, false), DockMove::ArcDock);
        assert_eq!(dock_move(false, true, false, false), DockMove::Slide);
        assert_eq!(dock_move(true, true, true, false), DockMove::ArcDock);
        assert_eq!(dock_move(true, true, false, false), DockMove::Slide);
        assert!((Curve::DockSlide.apply(0.5) - 0.5).abs() < 1e-4);
        assert!(Curve::DockSlide.apply(0.25) < 0.25);
    }

    #[test]
    fn a_zero_duration_motion_lands_at_once() {
        let now = Instant::now();
        let mut dock = Motion::rest(1.0);
        dock.go(0.0, Duration::ZERO, Curve::EaseOut, now);
        assert_eq!(dock.value(now), 0.0);
        assert!(!dock.running(now));
    }

    fn spec(response: f64, damping: f64) -> SpringSpec {
        SpringSpec { response, damping }
    }

    fn head_dock(dock: DockMove) -> (Duration, Curve) {
        match dock {
            DockMove::Jump => (Duration::ZERO, Curve::Linear),
            DockMove::ArcDock => (Duration::from_millis(100), Curve::EaseOut),
            DockMove::Slide => (Duration::from_millis(200), Curve::DockSlide),
        }
    }

    fn head_peek(wanted: bool, sidebar_field: bool, reduce: bool) -> (Duration, Curve) {
        let (duration, curve) = if wanted {
            (Duration::from_millis(150), Curve::EaseOut)
        } else if sidebar_field {
            (Duration::from_millis(150), Curve::EaseInOut)
        } else {
            (Duration::from_millis(150), Curve::EaseOut)
        };
        (if reduce { Duration::ZERO } else { duration }, curve)
    }

    const FLAGS: [bool; 2] = [false, true];

    #[test]
    fn unset_chrome_motion_keeps_every_dock_move_timing_from_head() {
        let unset = ChromeMotion::default();
        let mut cases = 0;
        for open in FLAGS {
            for animated in FLAGS {
                for sidebar_field in FLAGS {
                    for peek_out in FLAGS {
                        let dock = dock_move(open, animated, sidebar_field, peek_out);
                        assert_eq!(
                            dock_timing(dock, open, &unset),
                            head_dock(dock),
                            "open {open} animated {animated} sidebar_field {sidebar_field} peek_out {peek_out}"
                        );
                        cases += 1;
                    }
                }
            }
        }
        assert_eq!(cases, 16);
    }

    #[test]
    fn unset_chrome_motion_keeps_every_peek_timing_from_head() {
        let unset = ChromeMotion::default();
        for wanted in FLAGS {
            for sidebar_field in FLAGS {
                for reduce in FLAGS {
                    assert_eq!(
                        peek_timing(wanted, sidebar_field, reduce, &unset),
                        head_peek(wanted, sidebar_field, reduce),
                        "wanted {wanted} sidebar_field {sidebar_field} reduce {reduce}"
                    );
                }
            }
        }
    }

    #[test]
    fn set_springs_drive_the_dock_and_peek_and_reduce_motion_still_jumps() {
        let motion = ChromeMotion {
            sidebar_show: Some(spec(0.25, 0.9)),
            sidebar_hide: Some(spec(0.15, 0.95)),
            peek_in: Some(spec(0.25, 0.9)),
            peek_out: Some(spec(0.15, 0.95)),
            ..ChromeMotion::default()
        };
        assert_eq!(
            dock_timing(DockMove::Slide, true, &motion),
            spring_motion(spec(0.25, 0.9))
        );
        assert_eq!(
            dock_timing(DockMove::ArcDock, false, &motion),
            spring_motion(spec(0.15, 0.95))
        );
        assert_eq!(
            dock_timing(DockMove::Slide, false, &motion),
            spring_motion(spec(0.15, 0.95))
        );
        assert_eq!(
            dock_timing(dock_move(true, false, true, false), true, &motion).0,
            Duration::ZERO
        );
        assert_eq!(
            peek_timing(true, true, false, &motion),
            spring_motion(spec(0.25, 0.9))
        );
        assert_eq!(
            peek_timing(false, false, false, &motion),
            spring_motion(spec(0.15, 0.95))
        );
        assert_eq!(peek_timing(true, true, true, &motion).0, Duration::ZERO);
        assert_eq!(peek_timing(false, true, true, &motion).0, Duration::ZERO);
    }

    #[test]
    fn spring_motion_keeps_its_spec_in_whole_units() {
        let (_, curve) = spring_motion(spec(0.25, 0.9));
        assert_eq!(
            curve,
            Curve::Spring {
                response_ms: 250,
                damping_permille: 900
            }
        );
    }

    #[test]
    fn an_underdamped_spring_ends_when_it_first_reaches_its_target() {
        for damping in [0.8, 0.85, 0.9, 0.95] {
            let spring = Spring::new(0.18, damping);
            let (duration, _) = spring_motion(spec(0.18, damping));
            let arrival = first_arrival(spring).expect("an underdamped spring arrives");
            assert!((spring.value(arrival, 0.0) - 1.0).abs() < 1e-9, "{damping}");
            assert!(spring.value(arrival * 0.99, 0.0) < 1.0, "{damping}");
            let expected = arrival.min(spring.settling_time(SPRING_SETTLE_EPSILON));
            assert!(
                (duration.as_secs_f64() - expected).abs() < 1e-6,
                "{damping}"
            );
            assert!(
                duration < Duration::from_millis(400),
                "{damping}: {duration:?}"
            );
        }
    }

    #[test]
    fn a_critically_damped_spring_lasts_its_settling_time() {
        let (duration, _) = spring_motion(spec(0.25, 1.0));
        let settle = Spring::new(0.25, 1.0).settling_time(SPRING_SETTLE_EPSILON);
        assert!((duration.as_secs_f64() - settle).abs() < 1e-6);
    }

    #[test]
    fn the_sidebar_spring_never_shows_an_overshoot_at_any_refresh_rate() {
        let start = Instant::now();
        for hz in [60u64, 90, 120, 144] {
            let (duration, curve) = spring_motion(spec(0.18, 0.8));
            for to in [1.0, 0.0] {
                let mut dock = Motion::rest(1.0 - to);
                dock.go(to, duration, curve, start);
                let frame = Duration::from_nanos(1_000_000_000 / hz);
                let mut at = start;
                let mut last = dock.value(at);
                while dock.running(at) {
                    at += frame;
                    let value = dock.value(at);
                    assert!((0.0..=1.0).contains(&value), "{hz} Hz: {value}");
                    if to > 0.5 {
                        assert!(value >= last, "{hz} Hz rises: {value} after {last}");
                    } else {
                        assert!(value <= last, "{hz} Hz falls: {value} after {last}");
                    }
                    last = value;
                }
                assert_eq!(last, to, "{hz} Hz lands");
            }
        }
    }

    #[test]
    fn spring_curves_rise_monotonically_never_pass_one_and_end_at_one() {
        for response in [0.08, 0.15, 0.25, 0.4, 0.6] {
            for damping in [0.8, 0.85, 0.9, 0.93, 0.95, 0.99, 1.0] {
                let (_, curve) = spring_motion(spec(response, damping));
                let mut last = 0.0;
                for step in 0..=2000 {
                    let value = curve.apply(step as f32 / 2000.0);
                    assert!(
                        value >= last && value <= 1.0,
                        "{curve:?} at {step}: {value} after {last}"
                    );
                    last = value;
                }
                assert_eq!(curve.apply(0.0), 0.0);
                assert_eq!(curve.apply(1.0), 1.0);
            }
        }
    }

    #[test]
    fn a_spring_motion_follows_real_elapsed_time_whatever_the_frame_rate() {
        let start = Instant::now();
        let (duration, curve) = spring_motion(spec(0.25, 0.9));
        let spring = Spring::new(0.25, 0.9);
        let mut slow = Motion::rest(0.0);
        let mut fast = Motion::rest(0.0);
        slow.go(1.0, duration, curve, start);
        fast.go(1.0, duration, curve, start);
        let mut fast_frames = Vec::new();
        for frame in 0..=72u64 {
            let at = start + Duration::from_micros(frame * 8_333);
            fast_frames.push((at, fast.value(at)));
        }
        for (frame, (at, fast_value)) in fast_frames.into_iter().enumerate() {
            let expected = spring.value(at.duration_since(start).as_secs_f64(), 0.0);
            if expected < 1.0 {
                assert!((f64::from(fast_value) - expected).abs() < 1e-4, "{frame}");
            }
            if frame % 2 == 0 {
                assert_eq!(slow.value(at), fast_value, "{frame}");
            }
        }
        assert_eq!(slow.value(start + duration), 1.0);
        assert!(!slow.running(start + duration));
    }

    #[test]
    fn a_spring_retargeted_mid_flight_starts_from_where_it_is() {
        let start = Instant::now();
        let (duration, curve) = spring_motion(spec(0.25, 1.0));
        let mut dock = Motion::rest(0.0);
        dock.go(1.0, duration, curve, start);
        let mid = start + Duration::from_millis(60);
        let at = dock.value(mid);
        assert!(at > 0.0 && at < 1.0);
        dock.go(0.0, duration, curve, mid);
        assert!((dock.value(mid) - at).abs() < 1e-6);
        assert_eq!(dock.value(mid + duration), 0.0);
    }
}
