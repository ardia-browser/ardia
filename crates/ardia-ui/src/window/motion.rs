use std::time::{Duration, Instant};

use ardia_state::chrome_motion::{ChromeMotion, SpringSpec};
use ardia_theme::motion::{CubicBezier, PEEK_IN_MS, Spring, ease_in_out_cubic, ease_out_cubic};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    EaseOut,
    EaseInOut,
    EaseInQuad,
    EaseInOutQuad,
    DockSlide,
    StripSettle,
    Linear,
    Spring {
        response_ms: u16,
        damping_permille: u16,
    },
}

pub const SPRING_SETTLE_EPSILON: f64 = 1e-3;

pub const PEEK_IN: Duration = Duration::from_millis(PEEK_IN_MS);
pub const PEEK_MOVE: (Duration, Curve) = (PEEK_IN, Curve::EaseOut);
pub const STRIP_PEEK_MOVE: (Duration, Curve) = (PEEK_IN, Curve::StripSettle);

pub(crate) fn begin_chrome_motion(window: &gpui::Window) {
    window.begin_material_motion();
    window.hold_interactive_motion();
}

const STRIP_SETTLE_SPAN: f32 = std::f32::consts::TAU
    / ardia_theme::motion::Spring::STRIP_DOCK.response as f32
    * PEEK_IN.as_secs_f32();

fn critically_damped(span: f32) -> f32 {
    1.0 - (1.0 + span) * (-span).exp()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockMove {
    Jump,
    Spring,
    HoverToDock,
    Slide,
}

pub fn dock_move(open: bool, animated: bool, strip: bool, peek_out: bool) -> DockMove {
    if !animated {
        DockMove::Jump
    } else if strip {
        DockMove::Slide
    } else if open && peek_out {
        DockMove::HoverToDock
    } else {
        DockMove::Spring
    }
}

pub const SETTLED_OFFSET: f32 = 0.002;
pub const SETTLED_SPEED: f32 = 0.05;
const SETTLE_SEARCH_LIMIT_MS: u32 = 1000;

pub fn dock_timing(dock: DockMove, open: bool, motion: &ChromeMotion) -> Option<(Duration, Curve)> {
    let spring = if open {
        motion.sidebar_show
    } else {
        motion.sidebar_hide
    };
    match dock {
        DockMove::Jump => None,
        DockMove::Spring | DockMove::HoverToDock | DockMove::Slide => spring.map(spring_motion),
    }
}

pub fn peek_timing(wanted: bool, reduce: bool, motion: &ChromeMotion) -> (Duration, Curve) {
    let spring = if wanted {
        motion.peek_in
    } else {
        motion.peek_out
    };
    let (duration, curve) = spring.map_or(PEEK_MOVE, spring_motion);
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
            Curve::StripSettle => {
                critically_damped(STRIP_SETTLE_SPAN * t) / critically_damped(STRIP_SETTLE_SPAN)
            }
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
struct SpringFlight {
    offset: f32,
    velocity: f32,
    omega: f32,
}

impl SpringFlight {
    fn offset_at(self, seconds: f32) -> f32 {
        let a = self.offset;
        let b = self.velocity + self.omega * a;
        let x = (a + b * seconds) * (-self.omega * seconds).exp();
        if x * a < 0.0 { 0.0 } else { x }
    }

    fn velocity_at(self, seconds: f32) -> f32 {
        if self.offset_at(seconds) == 0.0 && seconds > 0.0 {
            return 0.0;
        }
        let a = self.offset;
        let b = self.velocity + self.omega * a;
        (self.velocity - self.omega * b * seconds) * (-self.omega * seconds).exp()
    }

    fn settles_after(self) -> Duration {
        (0..=SETTLE_SEARCH_LIMIT_MS)
            .map(|ms| ms as f32 / 1000.0)
            .find(|&t| {
                self.offset_at(t).abs() < SETTLED_OFFSET
                    && self.velocity_at(t).abs() < SETTLED_SPEED
            })
            .map_or(
                Duration::from_millis(u64::from(SETTLE_SEARCH_LIMIT_MS)),
                Duration::from_secs_f32,
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    from: f32,
    to: f32,
    start: Option<Instant>,
    duration: Duration,
    curve: Curve,
    settle: f64,
    spring: Option<SpringFlight>,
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
            spring: None,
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
        let elapsed = now.saturating_duration_since(start);
        if elapsed >= self.duration {
            return self.to;
        }
        if let Some(flight) = self.spring {
            return self.to + flight.offset_at(elapsed.as_secs_f32());
        }
        let t = (elapsed.as_secs_f32() / self.duration.as_secs_f32()).min(1.0);
        self.from + (self.to - self.from) * self.curve.apply_settled(t, self.settle)
    }

    pub fn velocity(&self, now: Instant) -> f32 {
        let Some(start) = self.start.filter(|_| self.running(now)) else {
            return 0.0;
        };
        let elapsed = now.saturating_duration_since(start);
        if let Some(flight) = self.spring {
            return flight.velocity_at(elapsed.as_secs_f32());
        }
        let step = Duration::from_millis(1);
        let before = now
            .checked_sub(step)
            .filter(|at| *at >= start)
            .unwrap_or(now);
        let after = now + step;
        let span = after.saturating_duration_since(before).as_secs_f32();
        (self.value(after) - self.value(before)) / span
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
            spring: None,
        };
    }

    pub fn go_spring(&mut self, to: f32, spring: ardia_theme::motion::Spring, now: Instant) {
        let (from, velocity) = (self.value(now), self.velocity(now));
        let flight = SpringFlight {
            offset: from - to,
            velocity,
            omega: spring.angular_frequency() as f32,
        };
        let duration = if flight.omega.is_finite() && flight.omega > 0.0 {
            flight.settles_after()
        } else {
            Duration::ZERO
        };
        if duration.is_zero() {
            self.snap(to);
            return;
        }
        *self = Motion {
            from,
            to,
            start: Some(now),
            duration,
            curve: Curve::Linear,
            settle: 0.0,
            spring: Some(flight),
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
    fn vertical_sidebars_dock_on_a_spring_and_a_peek_morphs_into_the_dock() {
        assert_eq!(dock_move(true, false, false, false), DockMove::Jump);
        assert_eq!(dock_move(true, false, false, true), DockMove::Jump);
        assert_eq!(dock_move(true, true, false, true), DockMove::HoverToDock);
        assert_eq!(dock_move(false, true, false, true), DockMove::Spring);
        assert_eq!(dock_move(false, true, false, false), DockMove::Spring);
        assert_eq!(dock_move(true, true, false, false), DockMove::Spring);
        assert_eq!(dock_move(true, true, true, true), DockMove::Slide);
        assert_eq!(dock_move(false, true, true, false), DockMove::Slide);
        assert!((Curve::DockSlide.apply(0.5) - 0.5).abs() < 1e-4);
        assert!(Curve::DockSlide.apply(0.25) < 0.25);
    }

    #[test]
    fn the_dock_spring_rises_without_overshoot_and_settles_in_time() {
        let start = Instant::now();
        let ms = |n: u64| start + Duration::from_millis(n);
        let mut dock = Motion::rest(0.0);
        dock.go_spring(1.0, ardia_theme::motion::Spring::SIDEBAR_DOCK, start);
        assert_eq!(dock.value(start), 0.0);
        let samples: Vec<f32> = (0..=400).map(|n| dock.value(ms(n))).collect();
        assert!(
            samples.windows(2).all(|pair| pair[1] >= pair[0]),
            "{samples:?}"
        );
        assert!(samples.iter().all(|value| (0.0..=1.0).contains(value)));
        let at = |n: u64| dock.value(ms(n));
        assert!((0.35..0.65).contains(&at(50)), "{}", at(50));
        assert!((0.75..0.9).contains(&at(100)), "{}", at(100));
        assert!(at(150) > 0.9 && at(200) > 0.97, "{} {}", at(150), at(200));
        let end = dock.ends_at().expect("a spring has an end");
        let settle = end.duration_since(start);
        assert!(
            settle >= Duration::from_millis(220) && settle <= Duration::from_millis(340),
            "{settle:?}"
        );
        assert!(dock.running(end - Duration::from_millis(1)));
        assert!(!dock.running(end));
        assert_eq!(dock.value(end), 1.0);
        assert_eq!(dock.velocity(end), 0.0);
    }

    #[test]
    fn a_dock_spring_reverses_mid_flight_keeping_its_place_and_speed() {
        let start = Instant::now();
        let ms = |n: u64| start + Duration::from_millis(n);
        let mut dock = Motion::rest(1.0);
        dock.go_spring(0.0, ardia_theme::motion::Spring::SIDEBAR_DOCK, start);
        let turn = ms(60);
        let (place, speed) = (dock.value(turn), dock.velocity(turn));
        assert!(speed < -1.0, "{speed}");
        dock.go_spring(1.0, ardia_theme::motion::Spring::SIDEBAR_DOCK, turn);
        assert!((dock.value(turn) - place).abs() < 1e-6);
        assert!((dock.velocity(turn) - speed).abs() < 1e-3);
        let after: Vec<f32> = (60..=500).map(|n| dock.value(ms(n))).collect();
        let lowest = after.iter().cloned().fold(f32::INFINITY, f32::min);
        assert!(lowest < place && lowest >= 0.0, "{lowest} {place}");
        let steps: Vec<f32> = after.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(
            steps.iter().all(|step| step.abs() < 0.03),
            "no jump: {steps:?}"
        );
        assert!(after.iter().all(|value| *value <= 1.0));
        assert_eq!(*after.last().expect("samples"), 1.0);
        assert!(!dock.running(ms(500)));
    }

    #[test]
    fn a_spring_aimed_where_it_rests_lands_at_once() {
        let now = Instant::now();
        let mut dock = Motion::rest(1.0);
        dock.go_spring(1.0, ardia_theme::motion::Spring::SIDEBAR_DOCK, now);
        assert!(!dock.running(now));
        assert_eq!(dock.value(now), 1.0);
    }

    #[test]
    fn a_timed_motion_hands_its_speed_to_a_spring() {
        let start = Instant::now();
        let mut peek = Motion::rest(0.0);
        peek.go(1.0, Duration::from_millis(200), Curve::Linear, start);
        let mid = start + Duration::from_millis(100);
        assert!(
            (peek.velocity(mid) - 5.0).abs() < 0.05,
            "{}",
            peek.velocity(mid)
        );
        let place = peek.value(mid);
        peek.go_spring(0.0, ardia_theme::motion::Spring::SIDEBAR_DOCK, mid);
        assert!((peek.value(mid) - place).abs() < 1e-6);
        assert!(peek.velocity(mid) > 4.9);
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

    const FLAGS: [bool; 2] = [false, true];

    #[test]
    fn unset_chrome_motion_leaves_every_dock_move_to_its_own_motion() {
        let unset = ChromeMotion::default();
        let mut cases = 0;
        for open in FLAGS {
            for animated in FLAGS {
                for strip in FLAGS {
                    for peek_out in FLAGS {
                        let dock = dock_move(open, animated, strip, peek_out);
                        assert_eq!(
                            dock_timing(dock, open, &unset),
                            None,
                            "open {open} animated {animated} strip {strip} peek_out {peek_out}"
                        );
                        cases += 1;
                    }
                }
            }
        }
        assert_eq!(cases, 16);
    }

    #[test]
    fn unset_chrome_motion_keeps_every_peek_timing() {
        let unset = ChromeMotion::default();
        for wanted in FLAGS {
            for reduce in FLAGS {
                let (duration, curve) = PEEK_MOVE;
                assert_eq!(
                    peek_timing(wanted, reduce, &unset),
                    (if reduce { Duration::ZERO } else { duration }, curve),
                    "wanted {wanted} reduce {reduce}"
                );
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
            dock_timing(DockMove::Spring, true, &motion),
            Some(spring_motion(spec(0.25, 0.9)))
        );
        assert_eq!(
            dock_timing(DockMove::HoverToDock, true, &motion),
            Some(spring_motion(spec(0.25, 0.9)))
        );
        assert_eq!(
            dock_timing(DockMove::Spring, false, &motion),
            Some(spring_motion(spec(0.15, 0.95)))
        );
        assert_eq!(
            dock_timing(DockMove::Slide, false, &motion),
            Some(spring_motion(spec(0.15, 0.95)))
        );
        assert_eq!(
            dock_timing(dock_move(true, false, false, false), true, &motion),
            None
        );
        assert_eq!(
            peek_timing(true, false, &motion),
            spring_motion(spec(0.25, 0.9))
        );
        assert_eq!(
            peek_timing(false, false, &motion),
            spring_motion(spec(0.15, 0.95))
        );
        assert_eq!(peek_timing(true, true, &motion).0, Duration::ZERO);
        assert_eq!(peek_timing(false, true, &motion).0, Duration::ZERO);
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
