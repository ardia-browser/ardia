use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use ardia_theme::motion::{CubicBezier, LIBRARY_CURVE, Spring};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BounceShape {
    pub squash: f32,
    pub squash_at: Duration,
    pub peak: f32,
    pub peak_at: Duration,
    pub length: Duration,
    pub stagger: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplaceShape {
    pub small: f32,
    pub out: Duration,
    pub in_after: Duration,
    pub fade_in: Duration,
    pub spring_in: Spring,
}

pub const BOUNCE_SHAPE: BounceShape = BounceShape {
    squash: 0.88,
    squash_at: Duration::from_millis(190),
    peak: 1.05,
    peak_at: Duration::from_millis(410),
    length: Duration::from_millis(655),
    stagger: Duration::from_millis(50),
};

pub const REPLACE_SHAPE: ReplaceShape = ReplaceShape {
    small: 0.5,
    out: Duration::from_millis(150),
    in_after: Duration::from_millis(100),
    fade_in: Duration::from_millis(150),
    spring_in: Spring::new(0.22, 0.7),
};

pub const BOUNCE: Duration = BOUNCE_SHAPE.length;
pub const STAGGER: Duration = BOUNCE_SHAPE.stagger;
pub const BOUNCE_LAYERS: usize = 4;
pub const CARRY_FADE: Duration = Duration::from_millis(150);
pub const CONTENT: Duration = Duration::from_millis(120);
pub const PAGE: Duration = Duration::from_millis(200);
pub const PAGE_SHIFT: f32 = 14.0;
pub const SWAP_SCALE: f32 = REPLACE_SHAPE.small;
pub const SWAP_OUT: Duration = REPLACE_SHAPE.out;
pub const SWAP_IN_DELAY: Duration = REPLACE_SHAPE.in_after;
pub const SWAP_FADE_IN: Duration = REPLACE_SHAPE.fade_in;
pub const SWAP_IN: Spring = REPLACE_SHAPE.spring_in;
pub const LID_OPEN: Spring = Spring::new(0.34, 0.62);
pub const LID_CLOSE: Spring = Spring::new(0.24, 1.0);
pub const FINISHED_HOLD: Duration = Duration::from_millis(2400);
pub const PRESS_SCALE: f32 = 0.985;
pub const EDGE_FADE: Duration = Duration::from_millis(160);

const SETTLE: f64 = 0.001;

fn smooth(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

pub fn bounce_scale(elapsed: Duration) -> f32 {
    let BounceShape {
        squash,
        squash_at,
        peak,
        peak_at,
        length,
        ..
    } = BOUNCE_SHAPE;
    let leg = |from: f32, to: f32, start: Duration, end: Duration| {
        let share = (elapsed - start).as_secs_f32() / (end - start).as_secs_f32();
        from + (to - from) * smooth(share)
    };
    if elapsed >= length {
        1.0
    } else if elapsed < squash_at {
        leg(1.0, squash, Duration::ZERO, squash_at)
    } else if elapsed < peak_at {
        leg(squash, peak, squash_at, peak_at)
    } else {
        leg(peak, 1.0, peak_at, length)
    }
}

fn carry_left(elapsed: Duration) -> f32 {
    let share = (elapsed.as_secs_f32() / CARRY_FADE.as_secs_f32()).clamp(0.0, 1.0);
    1.0 - share * share * (3.0 - 2.0 * share)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kick {
    pub elapsed: Duration,
    carry: [f32; BOUNCE_LAYERS],
}

impl Kick {
    pub const fn fresh(elapsed: Duration) -> Kick {
        Kick {
            elapsed,
            carry: [0.0; BOUNCE_LAYERS],
        }
    }

    pub fn scale(&self, order: u8) -> f32 {
        let own = self
            .elapsed
            .checked_sub(STAGGER * u32::from(order))
            .map_or(1.0, bounce_scale);
        let carried = self.carry.get(usize::from(order)).copied().unwrap_or(0.0);
        own + carried * carry_left(self.elapsed)
    }

    pub fn length(order: u8) -> Duration {
        BOUNCE + STAGGER * u32::from(order)
    }

    fn carried_from(&self) -> [f32; BOUNCE_LAYERS] {
        let mut carry = [0.0; BOUNCE_LAYERS];
        for (order, offset) in carry.iter_mut().enumerate() {
            *offset = self.scale(order as u8) - 1.0;
        }
        carry
    }
}

pub fn eased(start: Option<Instant>, now: Instant, length: Duration, curve: CubicBezier) -> f32 {
    let Some(start) = start else {
        return 1.0;
    };
    let t = now.saturating_duration_since(start).as_secs_f64() / length.as_secs_f64().max(1e-6);
    if t >= 1.0 {
        1.0
    } else {
        curve.ease(t.max(0.0)) as f32
    }
}

pub fn content_in(start: Option<Instant>, now: Instant) -> f32 {
    eased(start, now, CONTENT, LIBRARY_CURVE)
}

pub fn page_in(start: Option<Instant>, now: Instant) -> f32 {
    eased(start, now, PAGE, LIBRARY_CURVE)
}

pub fn spring_progress(spring: Spring, start: Instant, now: Instant) -> (f32, bool) {
    let seconds = now.saturating_duration_since(start).as_secs_f64();
    let settle = spring.settling_time(SETTLE);
    if seconds >= settle {
        (1.0, false)
    } else {
        (spring.value(seconds, 0.0) as f32, true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub opacity: f32,
    pub scale: f32,
}

impl Shown {
    pub const ON: Shown = Shown {
        opacity: 1.0,
        scale: 1.0,
    };
    pub const OFF: Shown = Shown {
        opacity: 0.0,
        scale: SWAP_SCALE,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swap {
    on: bool,
    from: Shown,
    at: Option<Instant>,
}

impl Swap {
    pub fn new(on: bool) -> Swap {
        Swap {
            on,
            from: if on { Shown::ON } else { Shown::OFF },
            at: None,
        }
    }

    pub fn on(&self) -> bool {
        self.on
    }

    pub fn set(&mut self, on: bool, now: Instant, still: bool) {
        if on == self.on {
            return;
        }
        self.from = self.shown(now).0;
        self.on = on;
        self.at = (!still).then_some(now);
    }

    pub fn restart(&mut self, now: Instant, still: bool) {
        self.from = if self.on { Shown::OFF } else { Shown::ON };
        self.at = (!still).then_some(now);
    }

    pub fn shown(&self, now: Instant) -> (Shown, bool) {
        let target = if self.on { Shown::ON } else { Shown::OFF };
        let Some(at) = self.at else {
            return (target, false);
        };
        let (fade, scale_share, springing) = if self.on {
            let start = if self.from.opacity <= 0.0 {
                at + SWAP_IN_DELAY
            } else {
                at
            };
            let fade = eased(Some(start), now, SWAP_FADE_IN, CubicBezier::EASE_OUT_CUBIC);
            let (share, springing) = if now < start {
                (0.0, true)
            } else {
                spring_progress(SWAP_IN, start, now)
            };
            (fade, share, springing)
        } else {
            let fade = eased(Some(at), now, SWAP_OUT, CubicBezier::EASE_OUT_CUBIC);
            (fade, fade, fade < 1.0)
        };
        let shown = Shown {
            opacity: self.from.opacity + (target.opacity - self.from.opacity) * fade,
            scale: self.from.scale + (target.scale - self.from.scale) * scale_share,
        };
        (shown, springing || fade < 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lid {
    open: bool,
    from: f32,
    at: Option<Instant>,
}

impl Lid {
    pub fn new(open: bool) -> Lid {
        Lid {
            open,
            from: if open { 1.0 } else { 0.0 },
            at: None,
        }
    }

    pub fn set(&mut self, open: bool, now: Instant, still: bool) {
        if open == self.open {
            return;
        }
        self.from = self.value(now).0;
        self.open = open;
        self.at = (!still).then_some(now);
    }

    pub fn value(&self, now: Instant) -> (f32, bool) {
        let target = if self.open { 1.0 } else { 0.0 };
        let Some(at) = self.at else {
            return (target, false);
        };
        let spring = if self.open { LID_OPEN } else { LID_CLOSE };
        let (share, running) = spring_progress(spring, at, now);
        (self.from + (target - self.from) * share, running)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    on: bool,
    from: f32,
    at: Option<Instant>,
}

impl Fade {
    pub fn new(on: bool) -> Fade {
        Fade {
            on,
            from: if on { 1.0 } else { 0.0 },
            at: None,
        }
    }

    pub fn set(&mut self, on: bool, now: Instant, still: bool) {
        if on == self.on {
            return;
        }
        self.from = self.value(now).0;
        self.on = on;
        self.at = (!still).then_some(now);
    }

    pub fn value(&self, now: Instant) -> (f32, bool) {
        let target = if self.on { 1.0 } else { 0.0 };
        let share = eased(self.at, now, EDGE_FADE, CubicBezier::EASE_IN_OUT);
        (self.from + (target - self.from) * share, share < 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Press {
    at: Instant,
    carry: [f32; BOUNCE_LAYERS],
}

impl Press {
    fn kick(&self, now: Instant) -> Kick {
        Kick {
            elapsed: now.saturating_duration_since(self.at),
            carry: self.carry,
        }
    }
}

thread_local! {
    static BOUNCES: RefCell<HashMap<String, HashMap<&'static str, Press>>> =
        RefCell::new(HashMap::new());
}

pub fn start_bounce(window: &str, part: &'static str, now: Instant, still: bool) {
    BOUNCES.with(|cell| {
        let mut bounces = cell.borrow_mut();
        if still {
            if let Some(parts) = bounces.get_mut(window) {
                parts.remove(part);
            }
            return;
        }
        let carry = bounces
            .get(window)
            .and_then(|parts| parts.get(part))
            .map(|press| press.kick(now))
            .filter(|kick| kick.elapsed < Kick::length(BOUNCE_LAYERS as u8 - 1))
            .map_or([0.0; BOUNCE_LAYERS], |kick| kick.carried_from());
        let press = Press { at: now, carry };
        match bounces.get_mut(window) {
            Some(parts) => {
                parts.insert(part, press);
            }
            None => {
                bounces.insert(window.to_owned(), HashMap::from([(part, press)]));
            }
        }
    });
}

pub fn kick_at(window: &str, part: &'static str, now: Instant, length: Duration) -> Option<Kick> {
    BOUNCES.with(|cell| {
        let mut bounces = cell.borrow_mut();
        let parts = bounces.get_mut(window)?;
        let kick = parts.get(part)?.kick(now);
        if kick.elapsed >= length {
            parts.remove(part);
            if parts.is_empty() {
                bounces.remove(window);
            }
            return None;
        }
        Some(kick)
    })
}

pub fn bounce_at(
    window: &str,
    part: &'static str,
    now: Instant,
    length: Duration,
) -> Option<Duration> {
    kick_at(window, part, now, length).map(|kick| kick.elapsed)
}

pub fn forget_window(window: &str) {
    BOUNCES.with(|cell| cell.borrow_mut().remove(window));
}

#[cfg(test)]
pub fn bounces_kept() -> usize {
    BOUNCES.with(|cell| cell.borrow().values().map(HashMap::len).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn curve(step: Duration, until: Duration) -> Vec<(Duration, f32)> {
        let mut at = Duration::ZERO;
        let mut points = Vec::new();
        while at <= until {
            points.push((at, bounce_scale(at)));
            at += step;
        }
        points
    }

    fn index_at(points: &[(Duration, f32)], at: Duration) -> usize {
        points.iter().position(|(when, _)| *when == at).unwrap()
    }

    #[test]
    fn the_bounce_squashes_springs_past_rest_once_and_comes_home_on_three_monotone_legs() {
        let shape = BOUNCE_SHAPE;
        let points = curve(ms(1), BOUNCE);
        let bottom = index_at(&points, shape.squash_at);
        let top = index_at(&points, shape.peak_at);
        assert!((points[bottom].1 - shape.squash).abs() < 1e-6);
        assert!((points[top].1 - shape.peak).abs() < 1e-6);
        assert!(
            points[..=bottom]
                .windows(2)
                .all(|pair| pair[1].1 <= pair[0].1)
        );
        assert!(
            points[bottom..=top]
                .windows(2)
                .all(|pair| pair[1].1 >= pair[0].1)
        );
        assert!(points[top..].windows(2).all(|pair| pair[1].1 <= pair[0].1));
        let lowest = points
            .iter()
            .map(|(_, scale)| *scale)
            .fold(f32::MAX, f32::min);
        let highest = points.iter().map(|(_, scale)| *scale).fold(0.0, f32::max);
        assert_eq!((lowest, highest), (shape.squash, shape.peak));
        assert!(points[top..].iter().all(|(_, scale)| *scale >= 1.0));
    }

    #[test]
    fn the_bounce_is_gentle_beside_its_label_and_unhurried() {
        let shape = BOUNCE_SHAPE;
        assert!((0.85..=0.92).contains(&shape.squash));
        assert!((ms(140)..=ms(200)).contains(&shape.squash_at));
        assert!((1.03..=1.07).contains(&shape.peak));
        assert!((ms(600)..=ms(850)).contains(&shape.length));
        assert!(shape.squash_at < shape.peak_at && shape.peak_at < shape.length);
    }

    #[test]
    fn the_bounce_lands_on_rest_with_no_jump_at_the_end() {
        let last = bounce_scale(BOUNCE - Duration::from_nanos(1));
        assert!((last - 1.0).abs() < 1e-4);
        assert_eq!(bounce_scale(BOUNCE), 1.0);
        assert_eq!(bounce_scale(Duration::from_secs(5)), 1.0);
        assert_eq!(bounce_scale(Duration::ZERO), 1.0);
        let frame = Duration::from_nanos(8_333_333);
        let mut at = Duration::ZERO;
        while at < BOUNCE {
            assert!(
                (bounce_scale(at + frame) - bounce_scale(at)).abs() < 0.03,
                "{at:?}"
            );
            at += frame;
        }
    }

    #[test]
    fn layers_follow_the_same_curve_one_stagger_apart() {
        assert!((ms(40)..=ms(110)).contains(&STAGGER));
        for n in 0..600 {
            let kick = Kick::fresh(ms(n));
            let later = Kick::fresh(ms(n) + STAGGER);
            assert_eq!(kick.scale(0), later.scale(1));
            assert_eq!(kick.scale(1), later.scale(2));
        }
        assert_eq!(Kick::fresh(ms(40)).scale(1), 1.0);
    }

    #[test]
    fn a_bounce_runs_for_its_length_and_is_then_forgotten() {
        let start = Instant::now();
        let length = Kick::length(1);
        start_bounce("w1", "rail:media", start, false);
        let dip = kick_at("w1", "rail:media", start + BOUNCE_SHAPE.squash_at, length).unwrap();
        assert!((dip.scale(0) - BOUNCE_SHAPE.squash).abs() < 1e-4);
        assert_eq!(
            bounce_at("w1", "rail:media", start + ms(90), length),
            Some(ms(90))
        );
        assert_eq!(kick_at("w1", "rail:media", start + length, length), None);
        assert_eq!(bounces_kept(), 0);
    }

    #[test]
    fn a_press_mid_bounce_carries_on_from_where_every_layer_is() {
        let length = Kick::length(2);
        for again in (0..640).step_by(7) {
            let start = Instant::now();
            let window = format!("w-again-{again}");
            start_bounce(&window, "part", start, false);
            let pressed = start + ms(again);
            let before = kick_at(&window, "part", pressed, length);
            start_bounce(&window, "part", pressed, false);
            let after = kick_at(&window, "part", pressed, length).unwrap();
            for order in 0..3 {
                let was = before.map_or(1.0, |kick| kick.scale(order));
                assert!(
                    (after.scale(order) - was).abs() < 1e-5,
                    "again at {again} ms, layer {order}: {was} then {}",
                    after.scale(order)
                );
            }
            let frame = kick_at(&window, "part", pressed + ms(17), length).unwrap();
            assert!((frame.scale(0) - after.scale(0)).abs() < 0.08);
            let settled = kick_at(&window, "part", pressed + Kick::length(2) - ms(1), length);
            assert!(settled.is_some_and(|kick| (kick.scale(0) - 1.0).abs() < 0.002));
            forget_window(&window);
        }
    }

    #[test]
    fn reduce_motion_never_bounces_and_stops_one_already_running() {
        let start = Instant::now();
        start_bounce("w2", "footer", start, true);
        assert_eq!(kick_at("w2", "footer", start + ms(40), BOUNCE), None);
        start_bounce("w3", "footer", start, false);
        start_bounce("w3", "footer", start + ms(40), true);
        assert_eq!(kick_at("w3", "footer", start + ms(41), BOUNCE), None);
        forget_window("w3");
    }

    #[test]
    fn content_and_page_fades_use_their_lengths_and_jump_with_no_start() {
        let start = Instant::now();
        assert_eq!(content_in(None, start), 1.0);
        assert!(content_in(Some(start), start + ms(30)) < 1.0);
        assert_eq!(content_in(Some(start), start + CONTENT), 1.0);
        assert!(page_in(Some(start), start + ms(150)) < 1.0);
        assert_eq!(page_in(Some(start), start + PAGE), 1.0);
    }

    #[test]
    fn a_swap_shrinks_out_fast_and_reverses_from_where_it_is() {
        let start = Instant::now();
        let mut swap = Swap::new(true);
        assert_eq!(swap.shown(start), (Shown::ON, false));
        swap.set(false, start, false);
        let mut last = Shown::ON;
        for n in 1..=6 {
            let (now, _) = swap.shown(start + ms(n * 17));
            assert!(now.opacity <= last.opacity && now.scale <= last.scale);
            last = now;
        }
        let (half, running) = swap.shown(start + ms(40));
        assert!(running && half.opacity < 0.4 && half.scale < 0.8 && half.scale > SWAP_SCALE);
        assert_eq!(swap.shown(start + SWAP_OUT), (Shown::OFF, false));
        swap.set(true, start + ms(40), false);
        let (back, _) = swap.shown(start + ms(40));
        assert!((back.opacity - half.opacity).abs() < 1e-4);
        assert!((back.scale - half.scale).abs() < 1e-4);
        let (rest, running) = swap.shown(start + Duration::from_secs(2));
        assert!(!running);
        assert!((rest.scale - 1.0).abs() < 1e-3 && rest.opacity == 1.0);
    }

    #[test]
    fn an_incoming_glyph_waits_for_the_old_one_then_springs_from_its_small_size_past_rest() {
        let start = Instant::now();
        let mut swap = Swap::new(false);
        swap.set(true, start, false);
        let (waiting, running) = swap.shown(start + ms(45));
        assert!(running);
        assert_eq!(waiting, Shown::OFF);
        assert!((0.45..=0.65).contains(&SWAP_SCALE));
        let samples: Vec<Shown> = (0..60).map(|n| swap.shown(start + ms(n * 10)).0).collect();
        let peak = samples.iter().map(|shown| shown.scale).fold(0.0, f32::max);
        assert!(peak > 1.0 && peak < 1.04, "{peak}");
        assert!(
            samples
                .windows(2)
                .all(|pair| pair[1].opacity >= pair[0].opacity)
        );
        let (_, running) = swap.shown(start + ms(700));
        assert!(!running);
    }

    #[test]
    fn a_replace_never_shows_both_glyphs_strongly_at_once() {
        let start = Instant::now();
        let mut gone = Swap::new(true);
        gone.set(false, start, false);
        let mut came = Swap::new(false);
        came.set(true, start, false);
        let overlap = (0..400)
            .map(|n| {
                let now = start + ms(n);
                gone.shown(now).0.opacity.min(came.shown(now).0.opacity)
            })
            .fold(0.0, f32::max);
        assert!(overlap < 0.1, "{overlap}");
    }

    #[test]
    fn the_scroll_edge_fades_in_over_its_length_and_back_from_where_it_is() {
        let start = Instant::now();
        let mut edge = Fade::new(false);
        assert_eq!(edge.value(start), (0.0, false));
        edge.set(true, start, false);
        let (half, running) = edge.value(start + ms(80));
        assert!(running && half > 0.0 && half < 1.0);
        edge.set(false, start + ms(80), false);
        assert!((edge.value(start + ms(80)).0 - half).abs() < 1e-5);
        assert_eq!(edge.value(start + ms(80) + EDGE_FADE), (0.0, false));
        edge.set(true, start, true);
        assert_eq!(edge.value(start), (1.0, false));
    }

    #[test]
    fn reduce_motion_swaps_at_once() {
        let start = Instant::now();
        let mut swap = Swap::new(false);
        swap.set(true, start, true);
        assert_eq!(swap.shown(start), (Shown::ON, false));
        swap.set(false, start + ms(10), false);
        swap.set(true, start + ms(40), true);
        assert_eq!(swap.shown(start + ms(40)), (Shown::ON, false));
    }

    #[test]
    fn the_lid_springs_open_and_shut_and_jumps_under_reduce_motion() {
        let start = Instant::now();
        let mut lid = Lid::new(false);
        lid.set(true, start, false);
        let (opening, running) = lid.value(start + ms(60));
        assert!(running && opening > 0.0 && opening < 1.2);
        assert_eq!(lid.value(start + Duration::from_secs(3)), (1.0, false));
        lid.set(false, start + Duration::from_secs(3), true);
        assert_eq!(lid.value(start + Duration::from_secs(3)), (0.0, false));
    }
}
