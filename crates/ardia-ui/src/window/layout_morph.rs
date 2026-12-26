use std::time::Instant;

use ardia_state::model::EffectiveLayout;
use ardia_state::shortcuts::Platform;
use ardia_theme::layout::lights;
use ardia_theme::motion::{Spring, ease};

use crate::content::held_viewport::HeldPageSpans;
use crate::window::caption_buttons::{Spot, platform, wants_corner};
use crate::window::layout::docked_sidebar::strip_card_top;
use crate::window::layout::{ChromeLayout, LayoutInput, Rect, strip_rect};
use crate::window::motion::Motion;

const SIDEBAR_FADE_END: f32 = 0.58;
const STRIP_FADE_START: f32 = 0.28;
const MORPH_SHIFT_X: f32 = 10.0;
const MORPH_SHIFT_Y: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutMorphSlice {
    pub t: f32,
    pub sidebar_layout: EffectiveLayout,
    pub trailing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutMorphPose {
    pub active: bool,
    pub t: f32,
    pub sidebar_layout: EffectiveLayout,
    pub sidebar_opacity: f32,
    pub strip_opacity: f32,
    pub sidebar_shift: [f32; 2],
    pub strip_shift: [f32; 2],
}

impl Default for LayoutMorphPose {
    fn default() -> Self {
        Self {
            active: false,
            t: 0.0,
            sidebar_layout: EffectiveLayout::Sidebar,
            sidebar_opacity: 1.0,
            strip_opacity: 1.0,
            sidebar_shift: [0.0, 0.0],
            strip_shift: [0.0, 0.0],
        }
    }
}

impl LayoutMorphPose {
    pub fn at(t: f32, sidebar_layout: EffectiveLayout, trailing: bool) -> Self {
        let t = t.clamp(0.0, 1.0);
        let dir = if trailing { 1.0 } else { -1.0 };
        let sidebar_opacity = ease::out_quad((1.0 - t / SIDEBAR_FADE_END).clamp(0.0, 1.0));
        let strip_opacity =
            ease::out_quad(((t - STRIP_FADE_START) / (1.0 - STRIP_FADE_START)).clamp(0.0, 1.0));
        Self {
            active: true,
            t,
            sidebar_layout,
            sidebar_opacity,
            strip_opacity,
            sidebar_shift: [dir * MORPH_SHIFT_X * t, -MORPH_SHIFT_Y * t],
            strip_shift: [dir * MORPH_SHIFT_X * (1.0 - t), -MORPH_SHIFT_Y * (1.0 - t)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutMorph {
    motion: Motion,
    sidebar_layout: EffectiveLayout,
    trailing: bool,
}

impl LayoutMorph {
    pub fn at(layout: EffectiveLayout, trailing: bool) -> Self {
        Self {
            motion: Motion::rest(target_of(layout)),
            sidebar_layout: sidebar_kind_of(layout, EffectiveLayout::Sidebar),
            trailing,
        }
    }

    pub fn retarget(
        &mut self,
        next: EffectiveLayout,
        trailing: bool,
        reduce_motion: bool,
        now: Instant,
    ) -> Option<Instant> {
        self.sidebar_layout = sidebar_kind_of(next, self.sidebar_layout);
        if next != EffectiveLayout::TopStrip {
            self.trailing = trailing;
        }
        let target = target_of(next);
        if (self.motion.target() - target).abs() <= f32::EPSILON || reduce_motion {
            if reduce_motion {
                self.motion.snap(target);
            }
            return None;
        }
        self.motion.go_spring(target, Spring::SIDEBAR_DOCK, now);
        self.motion.ends_at()
    }

    pub fn snap(&mut self, layout: EffectiveLayout, trailing: bool) {
        self.sidebar_layout = sidebar_kind_of(layout, self.sidebar_layout);
        if layout != EffectiveLayout::TopStrip {
            self.trailing = trailing;
        }
        self.motion.snap(target_of(layout));
    }

    pub fn value(&self, now: Instant) -> f32 {
        self.motion.value(now).clamp(0.0, 1.0)
    }

    pub fn running(&self, now: Instant) -> bool {
        self.motion.running(now)
    }

    pub fn slice(&self, current: EffectiveLayout, now: Instant) -> Option<LayoutMorphSlice> {
        self.motion.running(now).then(|| LayoutMorphSlice {
            t: self.value(now),
            sidebar_layout: sidebar_kind_of(current, self.sidebar_layout),
            trailing: self.trailing,
        })
    }
}

pub(crate) fn morph_spot(layout: &ChromeLayout) -> Option<Spot> {
    if !layout.morph.active {
        return None;
    }
    Some(if layout.controls.is_none() {
        if layout.morph.sidebar_layout == EffectiveLayout::ArcSidebar {
            Spot::Bare
        } else {
            Spot::BareToolbar
        }
    } else if layout.morph.t >= 0.5 && layout.strip.is_some() {
        Spot::Strip
    } else if layout.morph.sidebar_layout == EffectiveLayout::ArcSidebar {
        Spot::ArcSidebar
    } else {
        Spot::DiaSidebar
    })
}

pub(crate) fn morph_docked_layout(
    mut out: ChromeLayout,
    input: LayoutInput,
    slice: LayoutMorphSlice,
    row_height: f32,
    row_center: f32,
) -> ChromeLayout {
    let (width, height, inset) = (out.width, out.height, out.frame.inset);
    let sidebar_width = out.sidebar_width;
    let arc = slice.sidebar_layout == EffectiveLayout::ArcSidebar;
    let trailing = slice.trailing;
    let t = slice.t.clamp(0.0, 1.0);
    let dock = input.dock.clamp(0.0, 1.0);
    let (sidebar_share, strip_share) = ((1.0 - t) * dock, t * dock);
    let docked_left = out.frame.card_left_at(sidebar_share, sidebar_width);
    let (card_x, card_right) = if trailing {
        (inset, width - docked_left)
    } else {
        (docked_left, width - inset)
    };
    let top = strip_card_top(inset, strip_share);
    let card = Rect::new(
        card_x,
        top,
        (card_right - card_x).max(0.0),
        (height - top - inset).max(0.0),
    );
    let docked_x = if trailing { width - sidebar_width } else { 0.0 };
    let docked = Rect::new(docked_x, 0.0, sidebar_width, height);
    let sidebar = (sidebar_share > 0.0).then_some(docked);
    let sidebar_clip = sidebar.map(|rect| {
        let shown = (sidebar_width * sidebar_share).clamp(0.0, rect.w);
        let x = if trailing {
            rect.right() - shown
        } else {
            rect.x
        };
        Rect::new(x, 0.0, shown, height)
    });
    let strip = (strip_share > 0.0).then(|| strip_rect(width));
    let base_center = if arc {
        lights::ARC_CENTER
    } else {
        lights::center(inset, input.compact)
    };
    let s_controls = [docked.x.max(0.0) + base_center[0], base_center[1]];
    let s_lights = if trailing && !arc && platform() == Platform::Mac {
        base_center
    } else {
        s_controls
    };
    let t_lights = lights::TOP_STRIP_CENTER;
    let lerp = |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let light_pos = lerp(s_lights, t_lights);
    let control_pos = if trailing {
        if t < 0.5 {
            [
                card.right().max(docked.x.max(0.0)) + base_center[0],
                base_center[1],
            ]
        } else {
            t_lights
        }
    } else {
        lerp(s_controls, t_lights)
    };
    if arc && input.address != crate::window::layout::AddressChrome::Bare {
        let tb = (row_height * t).round();
        out.toolbar = tb;
        out.toolbar_row = tb;
        out.toolbar_place = if tb > 0.0 {
            crate::window::layout::ToolbarPlace::AbovePage
        } else if input.address.field_hidden() {
            crate::window::layout::ToolbarPlace::Nowhere
        } else {
            crate::window::layout::ToolbarPlace::InSidebar
        };
    }
    out.sidebar = sidebar;
    out.trailing = trailing;
    out.card = card;
    out.unreserved_card = card;
    out.held = HeldPageSpans::new(card, (width - 2.0 * inset).max(0.0));
    out.strip = strip;
    out.lights = (!input.full_screen && dock > 0.0).then_some(light_pos);
    out.controls = (dock > 0.0).then_some(control_pos);
    out.sidebar_clip = sidebar_clip;
    out.morph = LayoutMorphPose::at(t, slice.sidebar_layout, trailing);
    let spot = Spot::of(&out);
    let corner_from = if arc {
        s_controls[1]
    } else {
        inset + row_center
    };
    let corner_to = t_lights[1] + strip_rect(width).y;
    let corner_y = corner_from + (corner_to - corner_from) * strip_share;
    out.caption_corner = (!input.full_screen && wants_corner(platform(), spot, out.window_frame))
        .then_some([card.right(), corner_y]);
    out
}

fn target_of(layout: EffectiveLayout) -> f32 {
    if layout == EffectiveLayout::TopStrip {
        1.0
    } else {
        0.0
    }
}

fn sidebar_kind_of(layout: EffectiveLayout, fallback: EffectiveLayout) -> EffectiveLayout {
    if layout == EffectiveLayout::TopStrip {
        fallback
    } else {
        layout
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn morph_progresses_monotonically_without_overshoot_in_both_directions() {
        let start = Instant::now();
        let ms = |n: u64| start + Duration::from_millis(n);
        let mut morph = LayoutMorph::at(EffectiveLayout::Sidebar, false);
        assert!(!morph.running(start));
        assert_eq!(morph.value(start), 0.0);
        assert!(morph.slice(EffectiveLayout::Sidebar, start).is_none());

        let end = morph
            .retarget(EffectiveLayout::TopStrip, false, false, start)
            .expect("spring settles");
        assert!(morph.running(start));
        assert_eq!(morph.value(start), 0.0);
        let forward: Vec<f32> = (0..=400).map(|n| morph.value(ms(n))).collect();
        assert!(forward.windows(2).all(|pair| pair[1] >= pair[0]));
        assert!(forward.iter().all(|v| (0.0..=1.0).contains(v)));
        assert!(!morph.running(end));
        assert_eq!(morph.value(end), 1.0);
        assert!(morph.slice(EffectiveLayout::TopStrip, end).is_none());

        let back_start = end + Duration::from_millis(10);
        assert!(
            morph
                .retarget(EffectiveLayout::Sidebar, false, false, back_start)
                .is_some()
        );
        let backward: Vec<f32> = (0..=400)
            .map(|n| morph.value(back_start + Duration::from_millis(n)))
            .collect();
        assert!(backward.windows(2).all(|pair| pair[1] <= pair[0]));
        assert!(backward.iter().all(|v| (0.0..=1.0).contains(v)));
        assert_eq!(*backward.last().expect("settled"), 0.0);
    }

    #[test]
    fn mid_flight_reversal_is_continuous_at_every_step_and_settles_at_origin() {
        let start = Instant::now();
        for turn_ms in (10..=200).step_by(10) {
            let mut morph = LayoutMorph::at(EffectiveLayout::Sidebar, false);
            assert!(
                morph
                    .retarget(EffectiveLayout::TopStrip, false, false, start)
                    .is_some()
            );
            let turn = start + Duration::from_millis(turn_ms);
            let at_turn = morph.value(turn);
            assert!(
                morph
                    .retarget(EffectiveLayout::Sidebar, false, false, turn)
                    .is_some()
            );
            assert!(
                (morph.value(turn) - at_turn).abs() < 1e-6,
                "jump at {turn_ms}ms: {} vs {at_turn}",
                morph.value(turn)
            );
            let after: Vec<f32> = (0..=500)
                .map(|dt| morph.value(turn + Duration::from_millis(dt)))
                .collect();
            assert!(
                after
                    .windows(2)
                    .all(|pair| (pair[1] - pair[0]).abs() < 0.03),
                "step jump after {turn_ms}ms"
            );
            assert!(after.iter().all(|v| (0.0..=1.0).contains(v)));
            assert_eq!(*after.last().expect("settled"), 0.0);
            assert!(!morph.running(turn + Duration::from_millis(500)));
        }
    }

    #[test]
    fn rapid_triple_toggle_stays_bounded_and_settles_on_latest_target() {
        let start = Instant::now();
        let ms = |n: u64| start + Duration::from_millis(n);
        let mut morph = LayoutMorph::at(EffectiveLayout::ArcSidebar, true);
        assert!(
            morph
                .retarget(EffectiveLayout::TopStrip, false, false, start)
                .is_some()
        );
        let p1 = morph.value(ms(40));
        assert!(
            morph
                .retarget(EffectiveLayout::ArcSidebar, true, false, ms(40))
                .is_some()
        );
        assert!((morph.value(ms(40)) - p1).abs() < 1e-6);
        let p2 = morph.value(ms(95));
        assert!(
            morph
                .retarget(EffectiveLayout::TopStrip, false, false, ms(95))
                .is_some()
        );
        assert!((morph.value(ms(95)) - p2).abs() < 1e-6);
        let slice = morph
            .slice(EffectiveLayout::TopStrip, ms(120))
            .expect("in flight");
        assert_eq!(slice.sidebar_layout, EffectiveLayout::ArcSidebar);
        assert!(slice.trailing);
        assert!((0.0..=1.0).contains(&slice.t));
        assert_eq!(morph.value(ms(700)), 1.0);
        assert!(!morph.running(ms(700)));
    }

    #[test]
    fn reduce_motion_jumps_immediately_and_same_family_switch_does_not_morph() {
        let start = Instant::now();
        let mut morph = LayoutMorph::at(EffectiveLayout::Sidebar, false);
        assert!(
            morph
                .retarget(EffectiveLayout::ArcSidebar, false, false, start)
                .is_none()
        );
        assert!(!morph.running(start));
        assert_eq!(morph.value(start), 0.0);

        assert!(
            morph
                .retarget(EffectiveLayout::TopStrip, false, true, start)
                .is_none()
        );
        assert!(!morph.running(start));
        assert_eq!(morph.value(start), 1.0);

        assert!(
            morph
                .retarget(EffectiveLayout::Sidebar, false, true, start)
                .is_none()
        );
        assert!(!morph.running(start));
        assert_eq!(morph.value(start), 0.0);
    }

    #[test]
    fn pose_crossfades_and_shifts_symmetrically_for_left_and_right_sidebars() {
        for trailing in [false, true] {
            let at_start = LayoutMorphPose::at(0.0, EffectiveLayout::Sidebar, trailing);
            assert_eq!(at_start.sidebar_opacity, 1.0);
            assert_eq!(at_start.strip_opacity, 0.0);
            assert_eq!(at_start.sidebar_shift, [0.0, 0.0]);
            let at_end = LayoutMorphPose::at(1.0, EffectiveLayout::Sidebar, trailing);
            assert_eq!(at_end.sidebar_opacity, 0.0);
            assert_eq!(at_end.strip_opacity, 1.0);
            assert_eq!(at_end.strip_shift, [0.0, 0.0]);
            let at_mid = LayoutMorphPose::at(0.5, EffectiveLayout::Sidebar, trailing);
            assert!(at_mid.sidebar_opacity > 0.0 && at_mid.sidebar_opacity < 1.0);
            assert!(at_mid.strip_opacity > 0.0 && at_mid.strip_opacity < 1.0);
            assert_eq!(at_mid.sidebar_shift[0].is_sign_positive(), trailing);
            assert_eq!(at_mid.strip_shift[0].is_sign_positive(), trailing);
        }
    }
}
