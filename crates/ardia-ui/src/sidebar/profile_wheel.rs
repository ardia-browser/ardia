use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use std::time::{Duration, Instant};

use ardia_state::ProfileId;
use ardia_theme::motion::{Spring, SpringCurve};
use ardia_theme::tokens::{radius, space};
use gpui::{
    AnyElement, BoxShadow, Hsla, MouseButton, SharedString, deferred, div, point, prelude::*,
};

use crate::msg::{MenuTarget, Msg};
use crate::primitives::a11y::Accessible;
use crate::primitives::glass::{
    CONTROL_GLASS_STRENGTH, GlassState, control_glass_tint_of, surface_glass,
};
use crate::scale::px;
use crate::sidebar::motion_clock;
use crate::window::chrome::Chrome;

pub const TILE: f32 = 28.0;
pub const SIDE_SLOTS: f32 = 3.0;
const EDGE_GAP: f32 = 6.0;
const STEP: f32 = 0.32;
const RADIUS: f32 = 118.0;
const CORNER_RADIUS: f32 = 176.0;
const CORNER_SIDE: f32 = 2.0;
const CORNER_STEP: f32 = FRAC_PI_4 / (CORNER_SIDE + 1.6);
const TOP_LIFT: f32 = 110.0;
const PAD: f32 = 20.0;
const LABEL_ROOM: f32 = 30.0;
const NOTCH: f32 = 34.0;
const LINE: f32 = 16.0;
const SWELL: f32 = 0.14;
const LIFT: f32 = 3.0;
const PROFILE_TINT: f32 = 0.45;
const ACTIVE_DOT: f32 = 4.0;
const LIT_LIFT: f32 = 0.12;
const REACHABLE: f32 = 0.35;
pub const VEIL_REACH: (f32, f32) = (220.0, 300.0);
pub const VEIL_BLUR: f32 = 16.0;
pub const PEEK_BLUR: f32 = 14.0;
const TUNNEL: f32 = 24.0;
const TUNNEL_GAP: f32 = 4.0;
const TUNNEL_DEPTH: f32 = 0.7;
const BLUR_LEAD: f32 = 0.75;
const STAGGER: f32 = 0.016;
const OPEN_AFTER: Duration = Duration::from_millis(90);
const CLOSE_AFTER: Duration = Duration::from_millis(160);
const SNAP_AFTER: Duration = Duration::from_millis(120);
const REVEAL: Spring = Spring::new(0.42, 1.0);
const HIDE: Spring = Spring::new(0.3, 1.0);
const GLIDE: Spring = Spring::new(0.34, 1.0);
const HOVER: Spring = Spring::new(0.26, 1.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub opacity: f32,
    pub haze: f32,
}

mod draw;
mod face;
mod fence;
mod top;

use face::faces;

pub use draw::{veiled, wheel};
pub use top::pill;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    Up,
    Corner,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub scroll: Option<f32>,
    pub hot: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub color: Hsla,
}

pub fn reach(distance: f32, side: f32) -> f32 {
    let x = ((side + 1.5 - distance) / 1.8).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub fn side_slots(width: f32) -> f32 {
    let room = (width / 2.0 - TILE / 2.0 - EDGE_GAP) / RADIUS;
    (room.clamp(0.0, 1.0).asin() / STEP)
        .floor()
        .clamp(1.0, SIDE_SLOTS)
}

pub fn slot(offset: f32, center_x: f32, dot_y: f32, side: f32) -> Slot {
    let radius = RADIUS;
    let reach_end = side + 1.6;
    let angle = FRAC_PI_2 - offset.clamp(-reach_end, reach_end) * STEP;
    let hub = dot_y - TOP_LIFT + radius;
    let shown = reach(offset.abs(), side);
    Slot {
        x: center_x + radius * angle.cos(),
        y: hub - radius * angle.sin(),
        scale: 0.5 + 0.5 * shown,
        opacity: shown,
        haze: 1.0 - shown,
    }
}

pub fn arc_slot(offset: f32, center_x: f32, dot_y: f32, side: f32, opens: Opens) -> Slot {
    let up = slot(offset, center_x, dot_y, side);
    match opens {
        Opens::Up => up,
        Opens::Corner => {
            let reach_end = side + 1.6;
            let angle = 3.0 * FRAC_PI_4 - offset.clamp(-reach_end, reach_end) * CORNER_STEP;
            Slot {
                x: center_x + CORNER_RADIUS * angle.cos(),
                y: dot_y + CORNER_RADIUS * angle.sin(),
                ..up
            }
        }
    }
}

pub fn tunneled(slot: Slot, floor: f32, opens: Opens) -> Slot {
    let half = TILE * slot.scale / 2.0;
    let room = match opens {
        Opens::Up => floor - (slot.y + half),
        Opens::Corner => slot.y - half - floor,
    };
    let x = ((room - TUNNEL_GAP) / TUNNEL).clamp(0.0, 1.0);
    let sink = x * x * (3.0 - 2.0 * x);
    let opacity = slot.opacity * sink;
    Slot {
        opacity,
        haze: 1.0 - opacity,
        scale: slot.scale * (TUNNEL_DEPTH + (1.0 - TUNNEL_DEPTH) * sink),
        ..slot
    }
}

pub fn arc_center(middle: f32, width: f32, opens: Opens) -> f32 {
    let room = TILE / 2.0 + EDGE_GAP;
    match opens {
        Opens::Up => middle,
        Opens::Corner => middle.min(width - room),
    }
}

pub fn scroll_bounds(count: usize, side: f32) -> (f32, f32) {
    let last = count.saturating_sub(1) as f32;
    let middle = last / 2.0;
    (side.min(middle), (last - side).max(middle))
}

pub fn home(count: usize, active: usize, side: f32) -> f32 {
    let (low, high) = scroll_bounds(count, side);
    (active as f32).clamp(low, high)
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    start: Instant,
    curve: Option<SpringCurve>,
}

impl Glide {
    fn at(value: f32, now: Instant) -> Self {
        Glide {
            from: value,
            to: value,
            start: now,
            curve: None,
        }
    }

    fn value(&self, now: Instant) -> f32 {
        let Some(curve) = self.curve.filter(|_| !motion_clock::still()) else {
            return self.to;
        };
        if now < self.start {
            return self.from;
        }
        let seconds = now.duration_since(self.start).as_secs_f64();
        if seconds >= curve.settling_time(0.001) {
            return self.to;
        }
        self.from + (self.to - self.from) * curve.value(seconds, 0.0) as f32
    }

    fn running(&self, now: Instant) -> bool {
        self.curve.is_some_and(|curve| {
            !motion_clock::still()
                && (now < self.start
                    || now.duration_since(self.start).as_secs_f64() < curve.settling_time(0.001))
        })
    }

    fn toward(&mut self, to: f32, now: Instant, delay: f32, spring: Spring) {
        if (self.to - to).abs() < 1e-4 {
            return;
        }
        self.from = self.value(now);
        self.to = to;
        self.start = now + Duration::from_secs_f32(delay.max(0.0));
        self.curve = Some(spring.snapshot());
    }
}

#[derive(Clone, Copy, PartialEq)]
enum DotsPointer {
    Away,
    Resting,
    Pressed,
}

struct Wheel {
    open: bool,
    want: Option<(bool, Instant)>,
    dots: DotsPointer,
    over_panel: bool,
    reveal: Vec<Glide>,
    swell: Vec<Glide>,
    label: Glide,
    scroll: Glide,
    scroll_to: f32,
    spun: Option<Instant>,
    hot: Option<usize>,
    under: Option<usize>,
    pill: Option<gpui::Bounds<gpui::Pixels>>,
    held: Option<Pose>,
    dots_y: Option<f32>,
    count: usize,
    side: f32,
}

impl Default for Wheel {
    fn default() -> Self {
        let now = motion_clock::now();
        Wheel {
            open: false,
            want: None,
            dots: DotsPointer::Away,
            over_panel: false,
            reveal: Vec::new(),
            swell: Vec::new(),
            label: Glide::at(0.0, now),
            scroll: Glide::at(0.0, now),
            scroll_to: 0.0,
            spun: None,
            hot: None,
            under: None,
            pill: None,
            held: None,
            dots_y: None,
            count: 0,
            side: SIDE_SLOTS,
        }
    }
}

impl Wheel {
    fn aim(&mut self, now: Instant) {
        if self.held.is_some() {
            return;
        }
        let resting = self.dots == DotsPointer::Resting;
        let want = if self.open {
            self.over_panel || resting
        } else {
            resting
        };
        if want == self.open {
            self.want = None;
        } else if self.want.map(|(w, _)| w) != Some(want) {
            let wait = if want { OPEN_AFTER } else { CLOSE_AFTER };
            self.want = Some((want, now + wait));
        }
    }

    fn settle(&mut self, count: usize, side: f32, active: usize, allowed: bool, now: Instant) {
        if self.reveal.len() != count {
            let at = if self.open { 1.0 } else { 0.0 };
            self.reveal = vec![Glide::at(at, now); count];
            self.swell = vec![Glide::at(0.0, now); count];
        }
        let reshaped = self.count != count || self.side != side;
        self.count = count;
        self.side = side;
        if reshaped && self.spun.is_none() {
            let (low, high) = scroll_bounds(count, side);
            let fitted = self.scroll_to.clamp(low, high);
            if fitted != self.scroll_to {
                self.scroll_to = fitted;
                self.scroll.toward(fitted, now, 0.0, GLIDE);
            }
        }
        if let Some(pose) = self.held {
            self.pose(pose, active, now);
            return;
        }
        if !allowed {
            self.dots = DotsPointer::Away;
            self.over_panel = false;
            self.want = None;
            if self.open {
                self.set_open(false, active, now);
            }
        }
        if let Some((want, at)) = self.want
            && now >= at
        {
            self.want = None;
            self.set_open(want, active, now);
        }
        if let Some(at) = self.spun
            && now >= at + SNAP_AFTER
        {
            self.spun = None;
            let (low, high) = scroll_bounds(count, side);
            self.scroll_to = self.scroll_to.round().clamp(low, high);
            self.scroll.toward(self.scroll_to, now, 0.0, GLIDE);
        }
        self.follow_pointer(now);
    }

    fn pose(&mut self, pose: Pose, active: usize, now: Instant) {
        let scroll = pose
            .scroll
            .unwrap_or_else(|| home(self.count, active, self.side));
        self.open = true;
        self.want = None;
        self.spun = None;
        self.reveal = vec![Glide::at(1.0, now); self.count];
        self.scroll = Glide::at(scroll, now);
        self.scroll_to = scroll;
        self.under = pose.hot;
        self.hot = pose
            .hot
            .filter(|&index| index < self.count && self.reachable(index, now));
        self.swell = (0..self.count)
            .map(|index| Glide::at(if self.hot == Some(index) { SWELL } else { 0.0 }, now))
            .collect();
        self.label = Glide::at(if self.hot.is_some() { 1.0 } else { 0.0 }, now);
    }

    fn reachable(&self, index: usize, now: Instant) -> bool {
        let offset = index as f32 - self.scroll.value(now);
        reach(offset.abs(), self.side) >= REACHABLE
    }

    fn follow_pointer(&mut self, now: Instant) {
        let hot = self
            .under
            .filter(|_| self.open && self.spun.is_none())
            .filter(|&index| index < self.count && self.reachable(index, now));
        if hot != self.hot {
            self.heat(hot, now);
        }
    }

    fn set_open(&mut self, open: bool, active: usize, now: Instant) {
        self.open = open;
        self.over_panel = open;
        if open {
            let start = home(self.count, active, self.side);
            self.scroll = Glide::at(start, now);
            self.scroll_to = start;
        }
        let at = self.scroll.value(now);
        let far = self.side + 1.5;
        for (index, glide) in self.reveal.iter_mut().enumerate() {
            let order = (index as f32 - at).abs().min(far);
            let (target, delay, spring) = if open {
                (1.0, order * STAGGER, REVEAL)
            } else {
                (0.0, (far - order) * STAGGER * 0.45, HIDE)
            };
            glide.toward(target, now, delay, spring);
        }
        if !open {
            self.under = None;
            self.heat(None, now);
        }
    }

    fn heat(&mut self, hot: Option<usize>, now: Instant) {
        self.hot = hot;
        for (index, glide) in self.swell.iter_mut().enumerate() {
            let target = hot.map_or(0.0, |h| if index == h { SWELL } else { 0.0 });
            glide.toward(target, now, 0.0, HOVER);
        }
        let label = if hot.is_some() { 1.0 } else { 0.0 };
        self.label.toward(label, now, 0.0, HOVER);
    }

    fn spin(&mut self, delta: f32, lines: bool, now: Instant) {
        if !self.open || delta == 0.0 {
            return;
        }
        let (low, high) = scroll_bounds(self.count, self.side);
        let notch = self.scroll_to.round();
        self.scroll_to = (self.scroll_to + delta / NOTCH).clamp(low - 0.45, high + 0.45);
        if lines {
            self.scroll.toward(self.scroll_to, now, 0.0, GLIDE);
        } else {
            self.scroll = Glide::at(self.scroll_to, now);
        }
        self.spun = Some(now);
        if self.scroll_to.round() != notch {
            self.under = None;
        }
        self.follow_pointer(now);
    }

    fn shown(&self, now: Instant) -> bool {
        self.open || self.reveal.iter().any(|g| g.value(now) > 0.001)
    }

    fn moving(&self, now: Instant) -> bool {
        self.want.is_some()
            || self.spun.is_some()
            || self.scroll.running(now)
            || self.label.running(now)
            || self.reveal.iter().any(|g| g.running(now))
            || self.swell.iter().any(|g| g.running(now))
    }
}

crate::window::forget::window_state! {
    static WHEELS: HashMap<String, Wheel>;
}

fn with_wheel<R>(key: &str, f: impl FnOnce(&mut Wheel) -> R) -> R {
    WHEELS.with(|wheels| f(wheels.borrow_mut().entry(key.to_owned()).or_default()))
}

pub fn over_dots(key: &str, over: bool) {
    with_wheel(key, |w| {
        w.dots = match (over, w.dots) {
            (false, _) => DotsPointer::Away,
            (true, DotsPointer::Pressed) => DotsPointer::Pressed,
            (true, _) => DotsPointer::Resting,
        };
        w.aim(motion_clock::now());
    });
}

pub fn close(key: &str) {
    with_wheel(key, |w| {
        if w.open {
            w.dots = DotsPointer::Away;
            w.want = None;
            w.set_open(false, 0, motion_clock::now());
        }
    });
}

pub fn pressed_dots(key: &str) {
    with_wheel(key, |w| {
        w.dots = DotsPointer::Pressed;
        w.aim(motion_clock::now());
    });
}

pub fn hold(key: &str, pose: Option<Pose>) {
    with_wheel(key, |w| {
        if w.held == pose {
            return;
        }
        w.held = pose;
        if pose.is_none() {
            let now = motion_clock::now();
            w.dots = DotsPointer::Away;
            w.over_panel = false;
            w.aim(now);
        }
    });
}

pub fn dots_probe(key: &str, dots_y: f32) -> AnyElement {
    let key = key.to_owned();
    gpui::canvas(
        move |bounds, _, _| {
            let y = crate::scale::points(bounds.origin.y) + dots_y;
            with_wheel(&key, |w| w.dots_y = Some(y));
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

pub fn veil_center(key: &str) -> Option<f32> {
    with_wheel(key, |w| w.dots_y)
}

pub fn shown(key: &str, now: Instant) -> bool {
    with_wheel(key, |w| w.shown(now))
}

pub fn veil(key: &str, now: Instant) -> f32 {
    with_wheel(key, |w| {
        w.reveal
            .iter()
            .map(|g| g.value(now))
            .fold(0.0_f32, f32::max)
            .clamp(0.0, 1.0)
    })
}

pub fn moving(key: &str, now: Instant) -> bool {
    with_wheel(key, |w| w.moving(now))
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn blend(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    Hsla::from(gpui::Rgba {
        r: lerp(a.r, b.r, t),
        g: lerp(a.g, b.g, t),
        b: lerp(a.b, b.b, t),
        a: lerp(a.a, b.a, t),
    })
}

fn curve(from: (f32, f32), to: (f32, f32), t: f32) -> (f32, f32) {
    let bend = (lerp(from.0, to.0, 0.22), lerp(from.1, to.1, 0.92));
    let u = 1.0 - t;
    (
        u * u * from.0 + 2.0 * u * t * bend.0 + t * t * to.0,
        u * u * from.1 + 2.0 * u * t * bend.1 + t * t * to.1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_shows_its_slots_and_fades_the_rest() {
        assert_eq!(reach(0.0, 3.0), 1.0);
        assert!(reach(3.0, 3.0) > 0.9);
        assert!(reach(4.0, 3.0) > 0.1 && reach(4.0, 3.0) < 0.3);
        assert_eq!(reach(5.0, 3.0), 0.0);
    }

    #[test]
    fn the_centre_slot_sits_highest_and_the_ends_mirror() {
        let top = slot(0.0, 140.0, 400.0, 3.0);
        let left = slot(-3.0, 140.0, 400.0, 3.0);
        let right = slot(3.0, 140.0, 400.0, 3.0);
        assert!((top.x - 140.0).abs() < 1e-3);
        assert!((top.y - (400.0 - TOP_LIFT)).abs() < 1e-3);
        assert!(left.y > top.y && (left.y - right.y).abs() < 1e-3);
        assert!((140.0 - left.x - (right.x - 140.0)).abs() < 1e-3);
    }

    #[test]
    fn a_narrow_sidebar_shows_fewer_slots_without_squeezing_them() {
        assert_eq!(side_slots(280.0), 3.0);
        assert_eq!(side_slots(190.0), 2.0);
        for width in [160.0, 190.0, 240.0, 280.0, 400.0] {
            let side = side_slots(width);
            let edge = slot(side, width / 2.0, 400.0, side);
            assert!(edge.x + TILE / 2.0 <= width, "{width}");
            let next = slot(side - 1.0, width / 2.0, 400.0, side);
            assert!(
                (edge.x - next.x).hypot(edge.y - next.y) >= TILE + 2.0,
                "{width}"
            );
        }
    }

    #[test]
    fn scrolling_keeps_the_arc_full_and_opens_on_the_active_profile() {
        assert_eq!(scroll_bounds(12, 3.0), (3.0, 8.0));
        assert_eq!(scroll_bounds(4, 3.0), (1.5, 1.5));
        assert_eq!(home(12, 0, 3.0), 3.0);
        assert_eq!(home(12, 6, 3.0), 6.0);
        assert_eq!(home(12, 11, 3.0), 8.0);
        assert_eq!(home(12, 0, 2.0), 2.0);
    }

    #[test]
    fn the_corner_wheel_fans_a_quarter_arc_from_the_pill() {
        let pill = (1170.0, 20.0);
        let center = arc_center(pill.0, 1200.0, Opens::Corner);
        assert_eq!(center, pill.0);
        let middle = arc_slot(0.0, center, pill.1, CORNER_SIDE, Opens::Corner);
        assert!((middle.x - pill.0 + (middle.y - pill.1)).abs() < 1e-2);
        assert!(middle.x < pill.0 && middle.y > pill.1);
        let west = arc_slot(-CORNER_SIDE, center, pill.1, CORNER_SIDE, Opens::Corner);
        let south = arc_slot(CORNER_SIDE, center, pill.1, CORNER_SIDE, Opens::Corner);
        assert!(west.x < middle.x && west.y < middle.y);
        assert!(south.x > middle.x && south.y > middle.y);
        for offset in [-9.0, -3.6, -2.0, 0.0, 2.0, 3.6, 9.0] {
            let tile = arc_slot(offset, center, pill.1, CORNER_SIDE, Opens::Corner);
            assert!(tile.x <= pill.0 + 1e-3, "{offset}");
            assert!(tile.y >= pill.1 - 1e-3, "{offset}");
        }
        let next = arc_slot(1.0, center, pill.1, CORNER_SIDE, Opens::Corner);
        assert!((next.x - middle.x).hypot(next.y - middle.y) >= TILE + 8.0);
        let into_strip = tunneled(
            arc_slot(-3.6, center, pill.1, CORNER_SIDE, Opens::Corner),
            pill.1 + 20.0,
            Opens::Corner,
        );
        assert_eq!(into_strip.opacity, 0.0);
        assert_eq!(arc_center(140.0, 280.0, Opens::Up), 140.0);
    }

    #[test]
    fn tiles_blur_into_a_tunnel_and_are_gone_before_the_footer_line() {
        let dot_y = crate::sidebar::footer::switcher_band_top()
            + ardia_theme::layout::sidebar::SWITCHER_BAND_HEIGHT / 2.0;
        let at = |offset: f32| tunneled(slot(offset, 140.0, dot_y, 3.0), 0.0, Opens::Up);
        for offset in [0.0, 1.0, 2.0, 3.0] {
            assert!(at(offset).opacity > 0.9, "{offset}");
        }
        let mut last = 1.0;
        for step in 0..=16 {
            let tile = at(3.0 + step as f32 * 0.1);
            assert!(tile.opacity <= last + 1e-4);
            assert!((tile.haze - (1.0 - tile.opacity)).abs() < 1e-4);
            last = tile.opacity;
            if tile.y + TILE * tile.scale / 2.0 > -TUNNEL_GAP {
                assert_eq!(tile.opacity, 0.0, "{step}");
            }
        }
        assert_eq!(at(4.0).opacity, 0.0);
    }

    #[test]
    fn clashing_first_letters_get_two_letter_initials() {
        let names = [
            "Work",
            "Side project",
            "School",
            "Dev",
            "dev ops",
            "",
            "🎧 Music",
        ]
        .map(str::to_owned);
        assert_eq!(
            face::initials(&names),
            ["W", "SP", "Sc", "De", "DO", "", "M"].map(str::to_owned)
        );
    }

    fn open_wheel(now: Instant) -> Wheel {
        let mut wheel = Wheel::default();
        wheel.settle(12, 3.0, 5, true, now);
        wheel.set_open(true, 5, now);
        wheel
    }

    #[test]
    fn scrolling_hides_the_label_until_the_pointer_lands_again() {
        let now = motion_clock::now();
        let mut wheel = open_wheel(now);
        wheel.under = Some(5);
        wheel.follow_pointer(now);
        assert_eq!(wheel.hot, Some(5));
        wheel.spin(NOTCH * 2.0, false, now);
        assert_eq!(wheel.hot, None);
        let later = now + SNAP_AFTER + Duration::from_millis(1);
        wheel.settle(12, 3.0, 5, true, later);
        assert_eq!(wheel.hot, None);
        wheel.under = Some(7);
        wheel.follow_pointer(later);
        assert_eq!(wheel.hot, Some(7));
    }

    #[test]
    fn a_scroll_that_snaps_back_to_the_same_tile_brings_its_label_back() {
        let now = motion_clock::now();
        let mut wheel = open_wheel(now);
        wheel.under = Some(5);
        wheel.follow_pointer(now);
        wheel.spin(NOTCH * 0.3, false, now);
        assert_eq!(wheel.hot, None, "the label hides while the wheel turns");
        let later = now + SNAP_AFTER + Duration::from_millis(1);
        wheel.settle(12, 3.0, 5, true, later);
        assert_eq!(wheel.hot, Some(5));
    }

    #[test]
    fn losing_profiles_pulls_the_scroll_back_inside_the_new_bounds() {
        let now = motion_clock::now();
        let mut wheel = open_wheel(now);
        let (_, high) = scroll_bounds(12, 3.0);
        wheel.scroll = Glide::at(high, now);
        wheel.scroll_to = high;
        wheel.settle(11, 3.0, 5, true, now);
        let (_, fewer) = scroll_bounds(11, 3.0);
        assert_eq!(wheel.scroll_to, fewer);
    }

    #[test]
    fn holding_the_same_pose_keeps_the_pointer_state() {
        let key = "hold-keeps-pointer";
        hold(key, None);
        over_dots(key, true);
        hold(key, None);
        assert!(with_wheel(key, |w| w.dots == DotsPointer::Resting));
    }

    #[test]
    fn closing_puts_an_open_wheel_away() {
        let key = "close-puts-away";
        with_wheel(key, |w| {
            let now = motion_clock::now();
            w.settle(4, 3.0, 0, true, now);
            w.set_open(true, 0, now);
        });
        close(key);
        let later = motion_clock::now() + Duration::from_secs(2);
        assert!(!shown(key, later));
        assert_eq!(veil(key, later), 0.0);
    }

    #[test]
    fn a_tile_scrolled_into_the_faded_end_lets_go_of_its_label() {
        let now = motion_clock::now();
        let mut wheel = open_wheel(now);
        wheel.under = Some(8);
        wheel.follow_pointer(now);
        assert_eq!(wheel.hot, Some(8));
        wheel.scroll = Glide::at(3.0, now);
        wheel.follow_pointer(now);
        assert_eq!(wheel.hot, None);
    }
}
