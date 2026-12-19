use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, Hsla, IntoElement, Pixels, RenderImage, RenderOnce, Styled,
    TransformationMatrix, canvas, point, radians, size,
};
use image::{Frame, RgbaImage};

use crate::icon_picker::symbols::SymbolWeight;
use crate::library::model::Section;
use crate::library::motion::{self, Kick};
use crate::primitives::icons::Icon;
use crate::primitives::symbol_glyphs::{
    SymbolMask, SymbolRaster, cached_symbol_layer_mask, cached_symbol_mask, drawn_symbol_name,
};
use crate::scale::px;

mod paint;
mod pieces;
mod warm;

pub use paint::*;
pub use pieces::*;
pub use warm::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cut {
    Whole,
    Layer(u8),
    Elements(&'static [usize]),
    Above,
    Below,
    BandAbove,
    BandBelow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Still,
    Bounce,
    BounceSpin,
    BounceDrop,
    Lid,
}

impl Motion {
    const fn bounces(self) -> bool {
        matches!(
            self,
            Motion::Bounce | Motion::BounceSpin | Motion::BounceDrop
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pivot {
    Centre,
    Base,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub symbol: Cut,
    pub fallback: Cut,
    pub motion: Motion,
    pub order: u8,
}

const fn layer(symbol: Cut, fallback: Cut, motion: Motion, order: u8) -> Layer {
    Layer {
        symbol,
        fallback,
        motion,
        order,
    }
}

const fn bouncing(symbol: Cut, fallback: Cut, order: u8) -> Layer {
    layer(symbol, fallback, Motion::Bounce, order)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub symbol: &'static str,
    pub fallback: Icon,
    pub layers: &'static [Layer],
    pub pivot: Pivot,
}

const fn mark(symbol: &'static str, fallback: Icon, layers: &'static [Layer]) -> Mark {
    Mark {
        symbol,
        fallback,
        layers,
        pivot: Pivot::Centre,
    }
}

pub const MEDIA: Mark = mark(
    "photo.on.rectangle",
    Icon::PhotoStack,
    &[
        bouncing(Cut::Layer(1), Cut::Elements(&[0]), 1),
        bouncing(Cut::Layer(0), Cut::Elements(&[1, 2, 3]), 0),
    ],
);
pub const DOWNLOADS: Mark = mark(
    "arrow.down.circle",
    Icon::ArrowDownCircle,
    &[
        bouncing(Cut::Layer(1), Cut::Elements(&[0]), 0),
        layer(Cut::Layer(0), Cut::Elements(&[1]), Motion::BounceDrop, 1),
    ],
);
pub const PROFILES: Mark = mark(
    "square.stack",
    Icon::SquareStack,
    &[
        bouncing(Cut::BandAbove, Cut::Elements(&[1]), 2),
        bouncing(Cut::BandBelow, Cut::Elements(&[0]), 0),
    ],
);
pub const HISTORY: Mark = mark(
    "clock.arrow.circlepath",
    Icon::History,
    &[
        layer(Cut::Layer(1), Cut::Elements(&[0, 1]), Motion::BounceSpin, 0),
        bouncing(Cut::Layer(0), Cut::Elements(&[2]), 1),
    ],
);
pub const ARCHIVE: Mark = mark(
    "archivebox.fill",
    Icon::ArchiveBox,
    &[
        layer(Cut::Below, Cut::Below, Motion::Still, 0),
        layer(Cut::Above, Cut::Above, Motion::Lid, 0),
    ],
);
pub const FINISHED: Mark = mark(
    "checkmark.circle",
    Icon::CheckCircle,
    &[
        bouncing(Cut::Layer(1), Cut::Elements(&[0]), 0),
        bouncing(Cut::Layer(0), Cut::Elements(&[1]), 1),
    ],
);
pub const BLOCKED: Mark = mark(
    "exclamationmark.triangle",
    Icon::Warning,
    &[
        bouncing(Cut::Layer(1), Cut::Elements(&[0]), 0),
        bouncing(Cut::Layer(0), Cut::Elements(&[1]), 1),
    ],
);
pub const GRID: Mark = mark("square.grid.2x2", Icon::Grid, &[]);
pub const LIST: Mark = mark("list.bullet", Icon::ListBullet, &[]);
pub const FILTER: Mark = mark("line.3.horizontal.decrease.circle", Icon::FilterCircle, &[]);
pub const WAVEFORM: Mark = mark("waveform", Icon::Waveform, &[]);

pub const ALL: [Mark; 11] = [
    MEDIA, DOWNLOADS, PROFILES, HISTORY, ARCHIVE, FINISHED, BLOCKED, GRID, LIST, FILTER, WAVEFORM,
];

pub const FALLBACK_SHARE: f32 = 1.2;
pub const BOX_SPLIT: f32 = -3.125;
pub const SPIN_TURN: f32 = -360.0;
pub const DROP_DEPTH: f32 = 2.5;
pub const LID_SHIFT: f32 = -0.5;
pub const LID_LIFT: f32 = -2.5;
pub const LID_TILT: f32 = -10.0;

pub fn section(section: Section) -> Mark {
    match section {
        Section::Media => MEDIA,
        Section::Downloads => DOWNLOADS,
        Section::Profiles => PROFILES,
        Section::History => HISTORY,
    }
}

pub fn bounce_length(mark: Mark) -> Duration {
    let last = mark
        .layers
        .iter()
        .map(|layer| layer.order)
        .max()
        .unwrap_or(0);
    Kick::length(last)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub scale: f32,
    pub shift: (f32, f32),
    pub turn: f32,
}

impl Pose {
    pub const REST: Pose = Pose {
        scale: 1.0,
        shift: (0.0, 0.0),
        turn: 0.0,
    };
}

pub fn pose_of(layer: &Layer, bounce: Option<Kick>, lid: f32) -> Pose {
    match layer.motion {
        Motion::Still => Pose::REST,
        Motion::Lid => Pose {
            scale: 1.0,
            shift: (lid * LID_SHIFT, lid * LID_LIFT),
            turn: lid * LID_TILT,
        },
        Motion::Bounce => bounce.map_or(Pose::REST, |kick| Pose {
            scale: kick.scale(layer.order),
            ..Pose::REST
        }),
        Motion::BounceSpin => bounce.map_or(Pose::REST, |kick| Pose {
            scale: kick.scale(layer.order),
            turn: (SPIN_TURN * spun(kick.elapsed)) % 360.0,
            ..Pose::REST
        }),
        Motion::BounceDrop => bounce.map_or(Pose::REST, |kick| {
            let scale = kick.scale(layer.order);
            Pose {
                scale,
                shift: (0.0, DROP_DEPTH * dropped(scale)),
                ..Pose::REST
            }
        }),
    }
}

pub fn spun(elapsed: Duration) -> f32 {
    let share = (elapsed.as_secs_f32() / motion::BOUNCE.as_secs_f32()).clamp(0.0, 1.0);
    let eased = if share < 0.5 {
        4.0 * share * share * share
    } else {
        1.0 - (-2.0 * share + 2.0).powi(3) / 2.0
    };
    eased.clamp(0.0, 1.0)
}

pub fn dropped(scale: f32) -> f32 {
    (1.0 - scale) / (1.0 - motion::BOUNCE_SHAPE.squash)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Family {
    pub scale: f32,
    pub opacity: f32,
}

impl Family {
    pub const REST: Family = Family {
        scale: 1.0,
        opacity: 1.0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub mark: Mark,
    pub point: f32,
    pub weight: SymbolWeight,
    pub color: Hsla,
    pub bounce: Option<Kick>,
    pub lid: f32,
    pub family: Family,
}

impl Shown {
    pub fn new(mark: Mark, point: f32, color: Hsla) -> Shown {
        Shown {
            mark,
            point,
            weight: SymbolWeight::Regular,
            color,
            bounce: None,
            lid: 0.0,
            family: Family::REST,
        }
    }

    pub fn weight(self, weight: SymbolWeight) -> Shown {
        Shown { weight, ..self }
    }

    pub fn bounce(self, bounce: Option<Duration>) -> Shown {
        self.kick(bounce.map(Kick::fresh))
    }

    pub fn kick(self, bounce: Option<Kick>) -> Shown {
        Shown { bounce, ..self }
    }

    pub fn lid(self, lid: f32) -> Shown {
        Shown { lid, ..self }
    }

    pub fn family(self, family: Family) -> Shown {
        Shown { family, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::motion;

    #[test]
    fn every_library_glyph_resolves_to_its_own_icon_without_a_symbol_renderer() {
        let mut seen = std::collections::HashSet::new();
        for mark in ALL {
            assert_eq!(
                Icon::from_symbol(mark.symbol),
                Some(mark.fallback),
                "{mark:?}"
            );
            assert!(seen.insert(mark.fallback), "{mark:?}");
            assert!(resolves(mark, 14.0, 2.0), "{mark:?}");
            assert!(resolves_in_layers(mark, 19.0, 2.0), "{mark:?}");
        }
        for chosen in Section::ALL {
            assert!(ALL.contains(&section(chosen)));
            assert!(section(chosen).layers.len() >= 2);
        }
    }

    #[test]
    fn fallback_parts_pick_whole_elements_from_the_icon() {
        let (_, all) = svg_elements(Icon::History.svg()).unwrap();
        assert_eq!(all.len(), 3);
        let (_, box_parts) = svg_elements(Icon::ArchiveBox.svg()).unwrap();
        assert_eq!(box_parts.len(), 2);
        for mark in ALL {
            let (_, elements) = svg_elements(mark.fallback.svg()).unwrap();
            let mut used = Vec::new();
            for layer in mark.layers {
                if let Cut::Elements(chosen) = layer.fallback {
                    assert!(chosen.iter().all(|index| *index < elements.len()));
                    used.extend_from_slice(chosen);
                }
            }
            used.sort_unstable();
            used.dedup();
            assert!(
                used.is_empty() || used.len() == elements.len(),
                "{mark:?} leaves an element undrawn"
            );
        }
    }

    #[test]
    fn the_box_lid_and_body_split_its_glyph_with_nothing_lost() {
        let mask = fallback_mask(ARCHIVE.fallback, 14.0 * FALLBACK_SHARE, false, 2.0).unwrap();
        let (lid_from, lid_to) = rows_of(&mask, 2.0, Cut::Above);
        let (body_from, body_to) = rows_of(&mask, 2.0, Cut::Below);
        assert_eq!(
            (lid_from, lid_to, body_to),
            (0, body_from, mask.pixels_high)
        );
        let wide = mask.pixels_wide as usize;
        let ink = |from: u32, to: u32| {
            mask.alpha[from as usize * wide..to as usize * wide]
                .iter()
                .any(|value| *value > 0)
        };
        assert!(ink(lid_from, lid_to) && ink(body_from, body_to));
        let seam = &mask.alpha[lid_to as usize * wide..(lid_to as usize + 1) * wide];
        assert!(seam.iter().all(|value| *value < 128));
    }

    fn kick(ms: u64) -> Option<Kick> {
        Some(Kick::fresh(Duration::from_millis(ms)))
    }

    #[test]
    fn layers_bounce_in_turn_the_same_way_and_come_back_to_rest() {
        let stagger = motion::STAGGER.as_millis() as u64;
        for mark in [MEDIA, DOWNLOADS, PROFILES, HISTORY, FINISHED, BLOCKED] {
            let lead = mark.layers.iter().find(|layer| layer.order == 0).unwrap();
            let follow = mark.layers.iter().find(|layer| layer.order > 0).unwrap();
            let lag = stagger * u64::from(follow.order);
            assert_eq!(pose_of(follow, kick(lag - 10), 0.0), Pose::REST, "{mark:?}");
            assert!(pose_of(lead, kick(lag - 10), 0.0).scale < 1.0, "{mark:?}");
            for ms in (0..700).step_by(5) {
                assert_eq!(
                    pose_of(lead, kick(ms), 0.0).scale,
                    pose_of(follow, kick(ms + lag), 0.0).scale,
                    "{mark:?} at {ms}"
                );
                assert_eq!(pose_of(lead, kick(ms), 0.0).shift, (0.0, 0.0));
                if lead.motion == Motion::Bounce {
                    assert_eq!(pose_of(lead, kick(ms), 0.0).turn, 0.0);
                }
            }
            let done = Some(Kick::fresh(bounce_length(mark)));
            for layer in mark.layers {
                assert_eq!(pose_of(layer, done, 0.0), Pose::REST, "{mark:?}");
                assert_eq!(pose_of(layer, None, 0.0), Pose::REST, "{mark:?}");
            }
            assert_eq!(
                bounce_length(mark),
                motion::BOUNCE + motion::STAGGER * u32::from(follow.order)
            );
        }
    }

    #[test]
    fn the_history_ring_spins_one_turn_backwards_while_it_bounces() {
        let ring = HISTORY.layers[0];
        assert_eq!(ring.motion, Motion::BounceSpin);
        let half = motion::BOUNCE.as_millis() as u64 / 2;
        let midway = pose_of(&ring, kick(half), 0.0);
        assert!((midway.turn - SPIN_TURN / 2.0).abs() < 1.0, "{midway:?}");
        assert!(midway.scale != 1.0 || pose_of(&ring, kick(half / 2), 0.0).scale != 1.0);
        let turns: Vec<f32> = (0..motion::BOUNCE.as_millis() as u64)
            .step_by(5)
            .map(|ms| pose_of(&ring, kick(ms), 0.0).turn)
            .collect();
        assert!(turns.windows(2).all(|pair| pair[1] <= pair[0]), "{turns:?}");
        assert_eq!(pose_of(&ring, kick(700), 0.0).turn, 0.0);
    }

    #[test]
    fn the_download_arrow_dips_with_its_squash_and_lifts_with_its_stretch() {
        let arrow = DOWNLOADS.layers[1];
        assert_eq!(arrow.motion, Motion::BounceDrop);
        let lag = motion::STAGGER.as_millis() as u64;
        let squash = motion::BOUNCE_SHAPE.squash_at.as_millis() as u64 + lag;
        let dipped = pose_of(&arrow, kick(squash), 0.0);
        assert!((dipped.shift.1 - DROP_DEPTH).abs() < 1e-3, "{dipped:?}");
        assert!(dipped.scale < 1.0);
        let peak = motion::BOUNCE_SHAPE.peak_at.as_millis() as u64 + lag;
        assert!(pose_of(&arrow, kick(peak), 0.0).shift.1 < 0.0);
        assert_eq!(pose_of(&arrow, kick(900), 0.0), Pose::REST);
    }

    #[test]
    fn every_rail_and_footer_mark_bounces_from_its_centre() {
        for mark in [
            MEDIA, DOWNLOADS, PROFILES, HISTORY, ARCHIVE, FINISHED, BLOCKED,
        ] {
            assert_eq!(mark.pivot, Pivot::Centre, "{mark:?}");
        }
        let ink = Ink {
            left: 2.0,
            top: 4.0,
            right: 18.0,
            bottom: 20.0,
        };
        assert_eq!(ink.anchor(Pivot::Centre), (10.0, 12.0));
        assert_eq!(ink.anchor(Pivot::Base), (10.0, 20.0));
    }

    #[test]
    fn the_warm_list_holds_every_rail_section_mark() {
        assert_eq!(RAIL_MARKS, Section::ALL.map(section));
        assert_eq!(
            warm_masks(&RAIL_MARKS, 19.0, &[SymbolWeight::Regular], 2.0),
            0
        );
    }

    #[test]
    fn the_upper_card_of_the_stack_rides_on_the_top_of_the_lower_one() {
        let (top, base) = (6.0, 20.0);
        for ms in (0..560).step_by(5) {
            let lead = Kick::fresh(Duration::from_millis(ms)).scale(0);
            let moved_top = base + (top - base) * lead;
            assert!((top + ride(top, base, lead) - moved_top).abs() < 1e-4);
        }
        assert_eq!(ride(top, base, 1.0), 0.0);
        assert!(ride(top, base, 0.88) > 0.0 && ride(top, base, 1.06) < 0.0);
    }

    #[test]
    fn the_lid_follows_its_spring_value_and_the_body_stays_put() {
        let [body, lid] = [ARCHIVE.layers[0], ARCHIVE.layers[1]];
        assert_eq!(pose_of(&body, None, 1.0), Pose::REST);
        assert_eq!(pose_of(&body, kick(100), 1.0), Pose::REST);
        assert_eq!(pose_of(&lid, kick(100), 0.0), Pose::REST);
        assert_eq!(
            pose_of(&lid, None, 1.0),
            Pose {
                scale: 1.0,
                shift: (LID_SHIFT, LID_LIFT),
                turn: LID_TILT
            }
        );
    }

    #[test]
    fn selected_fallbacks_draw_heavier_than_resting_ones() {
        let light = fallback_mask(Icon::History, 23.0, false, 2.0).unwrap();
        let heavy = fallback_mask(Icon::History, 23.0, true, 2.0).unwrap();
        let ink = |mask: &SymbolMask| mask.alpha.iter().map(|v| u32::from(*v)).sum::<u32>();
        assert!(ink(&heavy) > ink(&light));
    }
}
