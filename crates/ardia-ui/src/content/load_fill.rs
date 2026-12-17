use std::time::{Duration, Instant};

pub use super::load_fill_paint::*;

pub const FLOOR: f32 = 0.1;
pub const TAIL: f32 = 120.0;
pub const CAP: f32 = 72.0;
pub const FRONT_SHARE: f32 = 0.4;
pub const TAIL_CEILING: f32 = 0.2;
pub const LINE: f32 = 1.5;
pub const TAIL_FADE: [f32; 6] = [1.0, 0.55, 0.38, 0.33, 0.3, 0.0];
pub const CAP_FADE: [f32; 10] = [1.0, 0.78, 0.59, 0.43, 0.3, 0.19, 0.11, 0.05, 0.01, 0.0];
pub const GLOW: [(f32, f32); 8] = [
    (0.0, 0.08),
    (0.07, 0.13),
    (0.45, 0.17),
    (0.65, 0.2),
    (0.78, 0.28),
    (0.87, 0.4),
    (0.94, 0.6),
    (1.0, 0.7),
];
pub const CORNER_TAPER: [f32; 5] = [0.09, 0.28, 0.52, 0.76, 0.96];
pub const LASTING_AFTER: Duration = Duration::from_millis(150);
pub const PULSE_WAIT: Duration = Duration::from_millis(1000);
pub const PULSE_STEP: f32 = 0.025;
pub const PULSE_PERIOD: Duration = Duration::from_millis(1800);
pub const PULSE_LOW: f32 = 0.87;
pub const SHOW: Duration = Duration::from_millis(200);
pub const PROGRESS: Duration = Duration::from_millis(250);
pub const FINISH: Duration = Duration::from_millis(300);
pub const HOLD: Duration = Duration::from_millis(200);
pub const HIDE: Duration = Duration::from_millis(250);

pub type Stop = (f32, f32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Front {
    pub tail: f32,
    pub cap: f32,
}

pub fn front_of(width: f32) -> Front {
    let scale = (width * FRONT_SHARE / TAIL).clamp(0.0, 1.0);
    Front {
        tail: TAIL * scale,
        cap: CAP * scale,
    }
}

pub fn filled_at(progress: f32, width: f32) -> f32 {
    if width <= 0.0 {
        return FLOOR;
    }
    let tail = front_of(width).tail;
    FLOOR.max(progress.min(1.0 - tail / width))
}

pub fn fading_past(body: f32, front: f32, falloff: &[f32]) -> Vec<Stop> {
    let span = body + front;
    if span <= 0.0 || falloff.len() < 2 {
        return vec![(0.0, 1.0)];
    }
    let last = (falloff.len() - 1) as f32;
    std::iter::once((0.0, 1.0))
        .chain(
            falloff
                .iter()
                .enumerate()
                .map(|(i, alpha)| ((body + front * i as f32 / last) / span, *alpha)),
        )
        .collect()
}

pub const EDGE_GLOW_SAMPLES: usize = 12;

pub fn edge_glow_falloff(depth: f32) -> f32 {
    (1.0 - depth.clamp(0.0, 1.0)).powi(3)
}

pub fn edge_side_falloff(inward: f32) -> f32 {
    let x = inward.clamp(0.0, 1.0);
    let smooth = x * x * (3.0 - 2.0 * x);
    smooth * smooth
}

pub fn edge_glow(height: f32) -> Vec<Stop> {
    let line = if height > 0.0 {
        (LINE / height).min(1.0)
    } else {
        1.0
    };
    let peak = GLOW.last().map_or(0.0, |stop| stop.1);
    let samples = EDGE_GLOW_SAMPLES as f32;
    [(0.0, 1.0), (line, 1.0)]
        .into_iter()
        .chain((0..=EDGE_GLOW_SAMPLES).map(|i| {
            let depth = i as f32 / samples;
            (line + depth * (1.0 - line), peak * edge_glow_falloff(depth))
        }))
        .collect()
}

pub fn centred_fade(edge_share: f32) -> Vec<Stop> {
    let edge = edge_share.clamp(0.0, 0.5);
    let samples = EDGE_GLOW_SAMPLES as f32;
    let rising = (0..=EDGE_GLOW_SAMPLES).map(|i| {
        let inward = i as f32 / samples;
        (edge * inward, edge_side_falloff(inward))
    });
    let falling = (0..=EDGE_GLOW_SAMPLES).rev().map(|i| {
        let inward = i as f32 / samples;
        (1.0 - edge * inward, edge_side_falloff(inward))
    });
    rising.chain(falling).collect()
}

pub fn pulse_since(since: Instant, now: Instant) -> f32 {
    let start = since + PULSE_WAIT;
    if now < start {
        return 0.0;
    }
    let t = now.saturating_duration_since(start).as_secs_f32() / PULSE_PERIOD.as_secs_f32();
    (1.0 - (std::f32::consts::TAU * t.fract()).cos()) / 2.0
}

pub fn pulse_brightness(pulse: f32) -> f32 {
    1.0 - (1.0 - PULSE_LOW) * pulse
}

pub(super) fn lined(glow: &[Stop], height: f32) -> Vec<Stop> {
    let line_top = if height > 0.0 {
        1.0 - LINE / height
    } else {
        1.0
    };
    glow.iter()
        .map(|(at, alpha)| (at * line_top, *alpha))
        .chain([(line_top, 1.0), (1.0, 1.0)])
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plate {
    pub glow: Vec<Stop>,
    pub fade: Vec<Stop>,
    pub extra: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plates {
    pub tail: Plate,
    pub cap: Plate,
    pub comet: Plate,
}

pub fn tail_part(glow: &[Stop]) -> Vec<Stop> {
    glow.iter()
        .map(|(at, a)| (*at, a.min(TAIL_CEILING)))
        .collect()
}

pub fn cap_part(glow: &[Stop]) -> Vec<Stop> {
    glow.iter()
        .map(|(at, a)| (*at, a - a.min(TAIL_CEILING)))
        .collect()
}

pub fn front_fade(plate: &Plate, width: f32, travel: f32, side: &[Stop]) -> Vec<Stop> {
    let plate_w = width + plate.extra;
    if width <= 0.0 || plate_w <= 0.0 {
        return vec![(0.0, 0.0), (1.0, 0.0)];
    }
    let mut at: Vec<f32> = plate
        .fade
        .iter()
        .map(|(x, _)| (travel + x * plate_w) / width)
        .chain(side.iter().map(|(x, _)| *x))
        .chain([0.0, 1.0])
        .filter(|x| x.is_finite())
        .map(|x| x.clamp(0.0, 1.0))
        .collect();
    at.sort_by(f32::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
    at.into_iter()
        .map(|x| {
            (
                x,
                stop_at(&plate.fade, (x * width - travel) / plate_w) * stop_at(side, x),
            )
        })
        .collect()
}

pub fn plates(width: f32, height: f32) -> Plates {
    let front = front_of(width);
    let tail_glow = tail_part(&GLOW);
    let cap_glow = cap_part(&GLOW);
    let cap_fade = fading_past(width, front.cap, &CAP_FADE);
    let mut comet_fade = cap_fade.clone();
    if let Some(first) = comet_fade.first_mut() {
        *first = (0.0, 0.0);
    }
    Plates {
        tail: Plate {
            glow: tail_glow,
            fade: fading_past(width, front.tail, &TAIL_FADE),
            extra: front.tail,
        },
        cap: Plate {
            glow: lined(&cap_glow, height),
            fade: cap_fade,
            extra: front.cap,
        },
        comet: Plate {
            glow: lined(&GLOW, height),
            fade: comet_fade,
            extra: front.cap,
        },
    }
}

pub fn stop_at(stops: &[Stop], at: f32) -> f32 {
    let Some(first) = stops.first() else {
        return 0.0;
    };
    if at <= first.0 {
        return first.1;
    }
    for pair in stops.windows(2) {
        let ((a, va), (b, vb)) = (pair[0], pair[1]);
        if at <= b {
            return if b - a <= f32::EPSILON {
                vb
            } else {
                va + (vb - va) * (at - a) / (b - a)
            };
        }
    }
    stops.last().map_or(0.0, |last| last.1)
}

pub fn ease_enter(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn ease_exit(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    from: f32,
    to: f32,
    start: Instant,
    delay: Duration,
    duration: Duration,
    exit: bool,
}

impl Glide {
    pub fn rest(value: f32, now: Instant) -> Self {
        Glide {
            from: value,
            to: value,
            start: now,
            delay: Duration::ZERO,
            duration: Duration::ZERO,
            exit: false,
        }
    }

    pub fn value(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed < self.delay {
            return self.from;
        }
        if self.duration.is_zero() {
            return self.to;
        }
        let t = (elapsed - self.delay).as_secs_f32() / self.duration.as_secs_f32();
        let eased = if self.exit {
            ease_exit(t)
        } else {
            ease_enter(t)
        };
        self.from + (self.to - self.from) * eased
    }

    pub fn running(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start) < self.delay + self.duration
            && (self.to - self.from).abs() > f32::EPSILON
    }

    pub fn ends(&self) -> Instant {
        self.start + self.delay + self.duration
    }

    fn go(&mut self, to: f32, duration: Duration, delay: Duration, exit: bool, now: Instant) {
        *self = Glide {
            from: self.value(now),
            to,
            start: now,
            delay,
            duration,
            exit,
        };
    }

    fn set(&mut self, value: f32, now: Instant) {
        *self = Glide::rest(value, now);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Loading,
    Finishing,
}

#[derive(Clone, Debug)]
pub struct LoadFill {
    pub phase: Phase,
    loading_since: Option<Instant>,
    filled: Glide,
    opacity: Glide,
    comet: Glide,
    glint: Glide,
    sheen_since: Option<Instant>,
    anchor: f32,
    progress: Option<f32>,
    waiting_since: Option<Instant>,
    width: f32,
    shows: &'static str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadFrame {
    pub filled: f32,
    pub opacity: f32,
    pub comet: f32,
    pub glint: f32,
    pub sheen: f32,
}

impl LoadFill {
    pub fn new(now: Instant) -> Self {
        Self::counting(now, "loading_field_shows")
    }

    pub fn counting(now: Instant, shows: &'static str) -> Self {
        LoadFill {
            phase: Phase::Idle,
            loading_since: None,
            filled: Glide::rest(0.0, now),
            opacity: Glide::rest(0.0, now),
            comet: Glide::rest(0.0, now),
            glint: Glide::rest(0.0, now),
            sheen_since: None,
            anchor: 0.0,
            progress: None,
            waiting_since: None,
            width: 0.0,
            shows,
        }
    }

    fn show(&mut self, progress: f32, now: Instant, still: bool) {
        ardia_telemetry::counts::count(self.shows);
        self.phase = Phase::Loading;
        self.filled.set(0.0, now);
        self.comet.set(0.0, now);
        self.opacity.go(1.0, SHOW, Duration::ZERO, false, now);
        self.sheen_since = (!still).then_some(now);
        if still {
            self.glint.set(0.0, now);
        } else {
            self.glint.go(1.0, SHOW, SHOW, false, now);
        }
        self.anchor = progress;
        self.waiting_since = (!still).then_some(now);
        self.progress = None;
        self.refit(progress, now, still);
    }

    fn refit(&mut self, progress: f32, now: Instant, still: bool) {
        if self.width <= 0.0 {
            return;
        }
        let to = filled_at(progress, self.width);
        if self.progress == Some(progress) && (self.filled.to - to).abs() < 1e-4 {
            return;
        }
        self.progress = Some(progress);
        if still {
            self.filled.set(to, now);
        } else {
            self.filled.go(to, PROGRESS, Duration::ZERO, false, now);
        }
    }

    fn finish(&mut self, now: Instant, still: bool) {
        self.phase = Phase::Finishing;
        self.waiting_since = None;
        self.progress = None;
        self.glint.go(0.0, FINISH, Duration::ZERO, true, now);
        if still {
            self.glint.set(0.0, now);
            self.filled.set(1.0, now);
            self.comet.set(1.0, now);
            self.opacity.go(0.0, HIDE, HOLD, true, now);
        } else {
            self.filled.go(1.0, FINISH, Duration::ZERO, false, now);
            self.comet.go(1.0, FINISH, Duration::ZERO, false, now);
            self.opacity.go(0.0, HIDE, FINISH + HOLD, true, now);
        }
    }

    pub fn sync(&mut self, loading: bool, progress: f32, width: f32, now: Instant, still: bool) {
        let resized = (self.width - width).abs() > 0.25;
        self.width = width;
        if loading {
            let since = *self.loading_since.get_or_insert(now);
            let lasting = now.saturating_duration_since(since) >= LASTING_AFTER;
            if lasting && self.phase != Phase::Loading {
                self.show(progress, now, still);
            } else if self.phase == Phase::Loading {
                if self.progress != Some(progress) {
                    if progress < self.anchor || progress - self.anchor >= PULSE_STEP {
                        self.anchor = progress;
                        self.waiting_since = (!still).then_some(now);
                    }
                    self.refit(progress, now, still);
                } else if resized {
                    self.progress = None;
                    self.refit(progress, now, still);
                }
                if still {
                    self.waiting_since = None;
                    self.sheen_since = None;
                    self.glint.set(0.0, now);
                }
            }
        } else {
            self.loading_since = None;
            if self.phase == Phase::Loading {
                self.finish(now, still);
            }
        }
        if self.phase == Phase::Finishing && now >= self.opacity.ends() {
            self.phase = Phase::Idle;
        }
    }

    pub fn pulse(&self, now: Instant) -> f32 {
        let Some(since) = self.waiting_since.filter(|_| self.phase == Phase::Loading) else {
            return 0.0;
        };
        pulse_since(since, now)
    }

    pub fn frame(&self, now: Instant) -> LoadFrame {
        let brightness = pulse_brightness(self.pulse(now));
        let sheen = self.sheen_since.and_then(|since| sheen_phase(since, now));
        LoadFrame {
            filled: self.filled.value(now),
            opacity: self.opacity.value(now) * brightness,
            comet: self.comet.value(now),
            glint: if sheen.is_some() {
                self.glint.value(now)
            } else {
                0.0
            },
            sheen: sheen.unwrap_or(0.0),
        }
    }

    pub fn animating(&self, now: Instant) -> bool {
        match self.phase {
            Phase::Idle => self.loading_since.is_some(),
            Phase::Loading => true,
            Phase::Finishing => now < self.opacity.ends(),
        }
    }

    pub fn shown(&self, now: Instant) -> bool {
        self.phase != Phase::Idle || self.opacity.value(now) > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{IntoElement, ParentElement, Styled, Window, div};

    #[test]
    fn the_sheen_lift_matches_mixing_toward_white() {
        let white = gpui::hsla(0.0, 0.0, 1.0, 1.0);
        let swatches = ardia_theme::ProfileColor::ALL
            .iter()
            .map(|color| crate::primitives::theme_bridge::hsla(color.spec().swatch));
        let sweep = (0..=10).map(|step| gpui::hsla(0.8, 0.6, step as f32 / 10.0, 1.0));
        for color in swatches.chain(sweep) {
            for t in [0.0, SHEEN_LIFT, 1.0] {
                let (want, got) = (
                    gpui::Rgba::from(mix(color, white, t)),
                    gpui::Rgba::from(toward_white(color, t)),
                );
                for (a, b) in [
                    (want.r, got.r),
                    (want.g, got.g),
                    (want.b, got.b),
                    (want.a, got.a),
                ] {
                    assert!(
                        (a - b).abs() < 1e-3,
                        "{color:?} at {t}: {want:?} vs {got:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_front_shrinks_with_narrow_fields() {
        assert_eq!(
            front_of(1000.0),
            Front {
                tail: 120.0,
                cap: 72.0
            }
        );
        let narrow = front_of(150.0);
        assert!((narrow.tail - 60.0).abs() < 1e-4);
        assert!((narrow.cap - 36.0).abs() < 1e-4);
    }

    #[test]
    fn the_fill_keeps_its_floor_and_leaves_room_for_the_tail() {
        assert_eq!(filled_at(0.0, 600.0), FLOOR);
        assert!((filled_at(0.5, 600.0) - 0.5).abs() < 1e-6);
        assert!((filled_at(1.0, 600.0) - (1.0 - 120.0 / 600.0)).abs() < 1e-6);
        assert_eq!(filled_at(0.5, 0.0), FLOOR);
    }

    #[test]
    fn fades_run_full_over_the_body_then_fall_off_past_the_front() {
        let fade = fading_past(400.0, 120.0, &TAIL_FADE);
        assert_eq!(fade[0], (0.0, 1.0));
        assert!((fade[1].0 - 400.0 / 520.0).abs() < 1e-6);
        assert_eq!(fade.last().map(|s| s.1), Some(0.0));
        assert!((stop_at(&fade, 0.2) - 1.0).abs() < 1e-6);
        let plates = plates(400.0, 30.0);
        assert_eq!(plates.comet.fade[0], (0.0, 0.0));
        assert!((plates.tail.glow.last().unwrap().1 - TAIL_CEILING).abs() < 1e-6);
        let cap_glow = drop_line(&plates.cap.glow);
        assert!((cap_glow.last().unwrap().1 - 0.5).abs() < 1e-6);
        assert!((cap_glow.last().unwrap().0 - (1.0 - LINE / 30.0)).abs() < 1e-6);
        assert_eq!(plates.cap.glow.last(), Some(&(1.0, 1.0)));
    }

    #[test]
    fn short_loads_never_show_and_lasting_loads_fade_in_then_sweep_out() {
        let t0 = Instant::now();
        let mut fill = LoadFill::new(t0);
        fill.sync(true, 0.2, 500.0, t0, false);
        assert_eq!(fill.phase, Phase::Idle);
        fill.sync(false, 0.2, 500.0, t0 + Duration::from_millis(100), false);
        assert_eq!(fill.phase, Phase::Idle);
        assert!(!fill.shown(t0 + Duration::from_millis(100)));

        let start = t0 + Duration::from_millis(200);
        fill.sync(true, 0.3, 500.0, start, false);
        fill.sync(true, 0.3, 500.0, start + LASTING_AFTER, false);
        assert_eq!(fill.phase, Phase::Loading);
        let shown = start + LASTING_AFTER + SHOW;
        let frame = fill.frame(shown + PROGRESS);
        assert!((frame.opacity - 1.0).abs() < 1e-4);
        assert!((frame.filled - 0.3).abs() < 1e-4);
        assert_eq!(frame.comet, 0.0);

        let done = shown + Duration::from_millis(500);
        fill.sync(false, 1.0, 500.0, done, false);
        assert_eq!(fill.phase, Phase::Finishing);
        let swept = fill.frame(done + FINISH);
        assert!((swept.filled - 1.0).abs() < 1e-4 && (swept.comet - 1.0).abs() < 1e-4);
        assert!((swept.opacity - 1.0).abs() < 1e-4);
        let gone = done + FINISH + HOLD + HIDE;
        fill.sync(false, 1.0, 500.0, gone, false);
        assert_eq!(fill.phase, Phase::Idle);
        assert_eq!(fill.frame(gone).opacity, 0.0);
    }

    #[test]
    fn stalled_progress_starts_a_gentle_pulse() {
        let t0 = Instant::now();
        let mut fill = LoadFill::new(t0);
        fill.sync(true, 0.4, 500.0, t0, false);
        fill.sync(true, 0.4, 500.0, t0 + LASTING_AFTER, false);
        let quiet = t0 + LASTING_AFTER + PULSE_WAIT;
        assert_eq!(fill.pulse(quiet), 0.0);
        let peak = quiet + PULSE_PERIOD / 2;
        assert!((fill.pulse(peak) - 1.0).abs() < 1e-3);
        assert!((fill.frame(peak).opacity - PULSE_LOW).abs() < 1e-3);
        fill.sync(true, 0.5, 500.0, peak, false);
        assert_eq!(fill.pulse(peak + Duration::from_millis(10)), 0.0);
        let mut still = LoadFill::new(t0);
        still.sync(true, 0.4, 500.0, t0, true);
        still.sync(true, 0.4, 500.0, t0 + LASTING_AFTER, true);
        assert_eq!(still.pulse(t0 + Duration::from_secs(5)), 0.0);
    }

    #[test]
    fn the_edge_glow_hangs_from_a_full_line_and_dies_out_well_before_its_bottom() {
        let height = 48.0;
        let stops = edge_glow(height);
        assert_eq!(stops[0], (0.0, 1.0));
        assert_eq!(stops[1], (LINE / height, 1.0));
        assert!((stops[2].1 - GLOW[GLOW.len() - 1].1).abs() < 1e-6);
        assert_eq!(stops.last(), Some(&(1.0, 0.0)));
        assert!(stops.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        assert!(stops[2..].windows(2).all(|pair| pair[0].1 >= pair[1].1));
        for at in [0.75, 0.8, 0.9, 0.95] {
            assert!(stop_at(&stops, at) < 0.02, "alpha {at} too strong");
        }
        let tail = &stops[stops.len() - 2..];
        let slope_per_pt = (tail[0].1 - tail[1].1) / ((tail[1].0 - tail[0].0) * height);
        assert!(slope_per_pt < 0.001, "bottom slope {slope_per_pt}");
        assert_eq!(edge_glow(0.0)[1], (1.0, 1.0));
    }

    #[test]
    fn the_centred_fade_dies_out_softly_at_both_sides_and_is_full_in_the_middle() {
        let width = 280.0;
        let edge = 0.4;
        let fade = centred_fade(edge);
        assert_eq!(fade.first(), Some(&(0.0, 0.0)));
        assert_eq!(fade.last(), Some(&(1.0, 0.0)));
        assert!((stop_at(&fade, 0.5) - 1.0).abs() < 1e-6);
        assert!((stop_at(&fade, 0.2) - stop_at(&fade, 0.8)).abs() < 1e-5);
        assert!(fade.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        for at in [0.03, 0.06, 0.94, 0.97] {
            assert!(stop_at(&fade, at) < 0.01, "side alpha at {at} too strong");
        }
        let outer = (fade[1].1 - fade[0].1) / ((fade[1].0 - fade[0].0) * width);
        assert!(outer < 0.001, "side slope {outer}");
    }

    #[test]
    fn the_edge_front_travels_with_the_fill_inside_the_softened_sides() {
        let width = 280.0;
        let side = centred_fade(0.4);
        let shapes = plates(width, 48.0);
        let lit = |filled: f32, at: f32| {
            stop_at(
                &front_fade(&shapes.cap, width, -width * (1.0 - filled), &side),
                at,
            )
        };
        assert!(lit(0.3, 0.6) < 0.05);
        assert!(lit(0.6, 0.6) > 0.5);
        assert!(lit(0.3, 0.45) < lit(0.6, 0.45));
        for filled in [0.1, 0.3, 0.6, 1.0] {
            let fade = front_fade(&shapes.cap, width, -width * (1.0 - filled), &side);
            assert_eq!(fade.first().map(|s| s.0), Some(0.0));
            assert_eq!(fade.last().map(|s| s.0), Some(1.0));
            assert!(fade.windows(2).all(|pair| pair[0].0 < pair[1].0));
            for at in [0.0, 0.03, 0.2, 0.5, 0.8, 0.97, 1.0] {
                assert!(stop_at(&fade, at) <= stop_at(&side, at) + 1e-5);
            }
        }
        let swept = front_fade(&shapes.comet, width, 0.0, &side);
        assert!(stop_at(&swept, 0.5) > 0.0);
        assert_eq!(stop_at(&swept, 0.0), 0.0);
        assert_eq!(
            front_fade(&shapes.cap, 0.0, 0.0, &side),
            vec![(0.0, 0.0), (1.0, 0.0)]
        );
    }

    #[test]
    fn the_tail_and_cap_parts_add_back_to_the_glow() {
        let glow = edge_glow(48.0);
        for ((tail, cap), whole) in tail_part(&glow).iter().zip(cap_part(&glow)).zip(&glow) {
            assert!(tail.1 <= TAIL_CEILING);
            assert!((tail.1 + cap.1 - whole.1).abs() < 1e-6);
        }
    }

    #[test]
    fn plates_drop_their_line_and_corners_fade_with_the_front() {
        assert_eq!(rim_radius(20.0, 30.0, 16.0), 10.0);
        let shapes = plates(400.0, 30.0);
        assert_eq!(drop_line(&shapes.cap.glow).len(), GLOW.len());
        assert!(fade_at(&shapes.cap, 400.0, 0.0, 8.0) > 0.99);
        assert_eq!(fade_at(&shapes.cap, 400.0, -1000.0, 8.0), 0.0);
    }

    #[test]
    fn the_second_colour_rises_with_progress_and_leaves_the_front_in_the_first() {
        let early = blend_ramp(0.2, 500.0);
        let late = blend_ramp(0.8, 500.0);
        assert!(stop_at(&late, 0.0) > stop_at(&early, 0.0));
        assert!(stop_at(&early, 0.1) > 0.0);
        for (ramp, filled) in [(&early, 0.2), (&late, 0.8)] {
            assert!(ramp.windows(2).all(|pair| pair[0].1 >= pair[1].1));
            assert_eq!(stop_at(ramp, filled), 0.0);
            assert_eq!(stop_at(ramp, 1.0), 0.0);
        }
        assert!(stop_at(&blend_ramp(1.0, 500.0), 0.0) <= BLEND_FULL);
        assert_eq!(blend_ramp(0.5, 0.0), vec![(0.0, 0.0), (1.0, 0.0)]);
        let plum = gpui::hsla(0.9, 0.4, 0.6, 1.0);
        assert!(!LoadColors::single(plum).blends());
        assert!(
            LoadColors {
                primary: plum,
                secondary: gpui::hsla(0.05, 0.9, 0.7, 1.0)
            }
            .blends()
        );
        let halfway = gpui::Rgba::from(mix(
            gpui::hsla(0.0, 0.0, 0.0, 1.0),
            gpui::hsla(0.0, 0.0, 1.0, 1.0),
            0.5,
        ));
        assert!((halfway.r - 0.5).abs() < 1e-3 && (halfway.a - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_sheen_sweeps_the_lit_body_then_rests_before_the_next_pass() {
        let t0 = Instant::now();
        assert_eq!(sheen_phase(t0, t0), Some(0.0));
        let mid = sheen_phase(t0, t0 + SHEEN_PERIOD.mul_f32(SHEEN_PASS / 2.0));
        assert!(mid.is_some_and(|p| (p - 0.5).abs() < 1e-3));
        assert_eq!(
            sheen_phase(t0, t0 + SHEEN_PERIOD.mul_f32((1.0 + SHEEN_PASS) / 2.0)),
            None
        );
        assert_eq!(sheen_phase(t0, t0 + SHEEN_PERIOD), Some(0.0));

        let width = 600.0;
        let filled = 0.5;
        for phase in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let band = sheen_band(phase, filled, width);
            assert!(band.windows(2).all(|pair| pair[0].0 < pair[1].0));
            assert!(band.iter().all(|(_, a)| (0.0..=1.0).contains(a)));
            let spacing = sheen_half(width) / SHEEN_SAMPLES as f32;
            let past = (filled * width + SHEEN_FRONT + spacing + 1.0) / width;
            assert_eq!(stop_at(&band, past), 0.0, "lit past the front at {phase}");
        }
        let centre = |phase: f32| {
            sheen_band(phase, filled, width)
                .into_iter()
                .fold(
                    (0.0, 0.0),
                    |best, stop| if stop.1 > best.1 { stop } else { best },
                )
                .0
        };
        assert!(centre(0.3) < centre(0.6));
        assert!((sheen_half(100.0) - 30.0).abs() < 1e-3);
    }

    #[test]
    fn the_sheen_shows_while_loading_fades_on_finish_and_never_runs_still() {
        let t0 = Instant::now();
        let shown = t0 + LASTING_AFTER;
        let mut fill = LoadFill::new(t0);
        fill.sync(true, 0.3, 500.0, t0, false);
        fill.sync(true, 0.3, 500.0, shown, false);
        assert_eq!(fill.frame(shown).glint, 0.0);
        let lit = fill.frame(shown + SHOW + SHOW);
        assert!((lit.glint - 1.0).abs() < 1e-4);
        assert!(sheen_alpha(lit) > 0.0);

        let done = shown + Duration::from_secs(2);
        fill.sync(false, 1.0, 500.0, done, false);
        assert!(fill.frame(done + FINISH).glint < 1e-4);

        let mut still = LoadFill::new(t0);
        still.sync(true, 0.3, 500.0, t0, true);
        still.sync(true, 0.3, 500.0, shown, true);
        for later in [SHOW, Duration::from_secs(1), Duration::from_secs(3)] {
            assert_eq!(still.frame(shown + later).glint, 0.0);
        }

        let mut turned = LoadFill::new(t0);
        turned.sync(true, 0.3, 500.0, t0, false);
        turned.sync(true, 0.3, 500.0, shown, false);
        turned.sync(true, 0.4, 500.0, shown + Duration::from_secs(1), true);
        assert_eq!(turned.frame(shown + Duration::from_secs(2)).glint, 0.0);
    }

    #[test]
    fn banded_rows_hold_one_alpha_each_and_follow_the_glow() {
        let glow = drop_line(&lined(&GLOW, 30.0));
        let rows = banded(&glow, 30.0, TINT_BANDS);
        assert_eq!(rows.len(), 2 * TINT_BANDS);
        assert!(rows.chunks(2).all(|pair| pair[0].1 == pair[1].1));
        assert!(rows[0].1 < rows[rows.len() - 1].1);
        assert_eq!(banded(&glow, 4.0, TINT_BANDS).len(), 16);
        assert_eq!(banded(&glow, 0.0, TINT_BANDS).len(), 2);
        let both = product(&[(0.0, 1.0), (1.0, 0.0)], &[(0.0, 0.0), (1.0, 1.0)]);
        assert_eq!(stop_at(&both, 0.0), 0.0);
        assert_eq!(stop_at(&both, 1.0), 0.0);
    }

    fn render_quad_count(
        cx: &mut gpui::TestAppContext,
        width: f32,
        height: f32,
        build: impl Fn() -> gpui::Div + 'static,
    ) -> usize {
        use gpui::{AppContext as _, Context, Render};

        struct Host {
            width: f32,
            height: f32,
            build: Box<dyn Fn() -> gpui::Div>,
        }

        impl Render for Host {
            fn render(
                &mut self,
                _window: &mut Window,
                _cx: &mut Context<Self>,
            ) -> impl IntoElement {
                div()
                    .relative()
                    .w(gpui::px(self.width))
                    .h(gpui::px(self.height))
                    .child((self.build)())
            }
        }

        let handle = cx.add_window(|_, _| Host {
            width,
            height,
            build: Box::new(build),
        });
        cx.update_window(handle.into(), |_, window, _| {
            window.refresh();
        })
        .expect("window");
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, _| window.painted_quads().len())
            .expect("quads")
    }

    #[gpui::test]
    fn load_fill_layers_keep_quad_counts_bounded_across_phases(cx: &mut gpui::TestAppContext) {
        let color = LoadColors::single(gpui::hsla(0.8, 0.6, 0.5, 1.0));
        let hidden = render_quad_count(cx, 600.0, 30.0, move || {
            layers(
                LoadFrame {
                    filled: 0.55,
                    opacity: 0.0,
                    comet: 0.0,
                    ..LoadFrame::default()
                },
                color,
                600.0,
                30.0,
                8.0,
            )
        });
        assert_eq!(hidden, 0);

        let loading = render_quad_count(cx, 600.0, 30.0, move || {
            layers(
                LoadFrame {
                    filled: 0.55,
                    opacity: 1.0,
                    comet: 0.0,
                    ..LoadFrame::default()
                },
                color,
                600.0,
                30.0,
                8.0,
            )
        });
        assert!(
            loading > 0 && loading < 600,
            "loading emitted {loading} quads"
        );

        let finishing = render_quad_count(cx, 600.0, 30.0, move || {
            layers(
                LoadFrame {
                    filled: 0.72,
                    opacity: 1.0,
                    comet: 0.5,
                    ..LoadFrame::default()
                },
                color,
                600.0,
                30.0,
                8.0,
            )
        });
        assert!(
            finishing > 0 && finishing < 1100,
            "finishing emitted {finishing} quads"
        );

        let pair = LoadColors {
            primary: gpui::hsla(0.9, 0.35, 0.6, 1.0),
            secondary: gpui::hsla(0.05, 1.0, 0.7, 1.0),
        };
        let glinting = LoadFrame {
            filled: 0.55,
            opacity: 1.0,
            glint: 1.0,
            sheen: 0.5,
            ..LoadFrame::default()
        };
        let rich = render_quad_count(cx, 600.0, 30.0, move || {
            layers(glinting, pair, 600.0, 30.0, 8.0)
        });
        assert!(
            rich > loading && rich < loading + 320,
            "blended loading emitted {rich} quads against {loading}"
        );
        let edge_rich = render_quad_count(cx, 280.0, 48.0, move || {
            edge_layers(glinting, pair, 280.0, 48.0, &centred_fade(0.4))
        });
        assert!(
            edge_rich > 0 && edge_rich < 2400,
            "blended edge emitted {edge_rich} quads"
        );

        let edge_hidden = render_quad_count(cx, 280.0, 48.0, move || {
            edge_layers(
                LoadFrame {
                    filled: 0.55,
                    opacity: 0.0,
                    comet: 0.0,
                    ..LoadFrame::default()
                },
                color,
                280.0,
                48.0,
                &centred_fade(0.4),
            )
        });
        assert_eq!(edge_hidden, 0);

        let edge_loading = render_quad_count(cx, 280.0, 48.0, move || {
            edge_layers(
                LoadFrame {
                    filled: 0.55,
                    opacity: 1.0,
                    comet: 0.0,
                    ..LoadFrame::default()
                },
                color,
                280.0,
                48.0,
                &centred_fade(0.4),
            )
        });
        assert!(
            edge_loading > 0 && edge_loading < 1400,
            "edge loading emitted {edge_loading} quads"
        );

        let edge_finishing = render_quad_count(cx, 280.0, 48.0, move || {
            edge_layers(
                LoadFrame {
                    filled: 0.72,
                    opacity: 1.0,
                    comet: 0.5,
                    ..LoadFrame::default()
                },
                color,
                280.0,
                48.0,
                &centred_fade(0.4),
            )
        });
        assert!(
            edge_finishing > 0 && edge_finishing < 2000,
            "edge finishing emitted {edge_finishing} quads"
        );
    }
}
