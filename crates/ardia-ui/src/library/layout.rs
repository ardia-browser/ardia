use std::time::Instant;

use ardia_theme::motion::LIBRARY_ROOM;

use std::cell::Cell;

use crate::library::model::{LibraryUi, Morph, RoomFollow, Section, WidthHold};
use crate::window::layout::Rect;

pub const RAIL_WIDTH: f32 = 96.0;
pub const RAIL_INSET: f32 = 7.0;
pub const PANEL_MIN: f32 = 240.0;
pub const PANEL_WANTED: f32 = 264.0;
pub const PAGE_KEEPS: f32 = 420.0;
pub const PROFILE_CARD: f32 = 180.0;
pub const PROFILE_GAP: f32 = 16.0;
pub const PROFILE_PAD: f32 = 16.0;
pub const PROFILE_ADD: f32 = 26.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MorphResize {
    #[default]
    Live,
    CommitAtRest,
}

pub const MORPH_RESIZE: MorphResize = MorphResize::Live;

pub fn wanted_panel(section: Section, profiles: usize) -> f32 {
    match section {
        Section::Profiles => {
            let n = profiles as f32;
            PANEL_WANTED.max(n * PROFILE_CARD + n * PROFILE_GAP + PROFILE_ADD + 2.0 * PROFILE_PAD)
        }
        _ => PANEL_WANTED,
    }
}

pub fn panel_width(section: Section, profiles: usize, sidebar_w: f32, window_w: f32) -> f32 {
    let fits = wanted_panel(section, profiles).min(window_w - RAIL_WIDTH - PAGE_KEEPS);
    PANEL_MIN.max(sidebar_w - RAIL_WIDTH).max(fits)
}

pub fn room_width(section: Section, profiles: usize, sidebar_w: f32, window_w: f32) -> f32 {
    RAIL_WIDTH + panel_width(section, profiles, sidebar_w, window_w)
}

pub fn quantized(points: f32, scale: f32) -> f32 {
    if scale > 0.0 && scale.is_finite() {
        (points * scale).round() / scale
    } else {
        points.round()
    }
}

pub fn growth(lead: f32, room: f32, base: f32, scale: f32) -> f32 {
    let span = (room - base).max(0.0);
    quantized(lead.clamp(0.0, 1.0) * span, scale)
}

pub fn card_growth(policy: MorphResize, lead: f32, resting: bool, live: f32, full: f32) -> f32 {
    match policy {
        MorphResize::Live => live,
        MorphResize::CommitAtRest if resting && lead >= 1.0 => full,
        MorphResize::CommitAtRest => 0.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide {
    pub sidebar: f32,
    pub library: f32,
}

pub fn slide(lead: f32, room: f32, trailing: bool) -> Slide {
    let lead = if lead.is_finite() {
        lead.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let room = room.max(0.0);
    let toward = if trailing { -1.0 } else { 1.0 };
    Slide {
        sidebar: toward * room * lead,
        library: -toward * room * (1.0 - lead),
    }
}

pub fn follow_room(
    follow: Option<RoomFollow>,
    wanted: f32,
    now: Instant,
    snap: bool,
) -> (f32, Option<RoomFollow>) {
    let Some(follow) = follow.filter(|_| !snap) else {
        return (
            wanted,
            Some(RoomFollow {
                from: wanted,
                to: wanted,
                start: now,
            }),
        );
    };
    let current = room_at(follow, now);
    let follow = if (follow.to - wanted).abs() > f32::EPSILON {
        RoomFollow {
            from: current,
            to: wanted,
            start: now,
        }
    } else {
        follow
    };
    (room_at(follow, now), Some(follow))
}

pub fn room_at(follow: RoomFollow, now: Instant) -> f32 {
    let seconds = now.saturating_duration_since(follow.start).as_secs_f64();
    let progress = LIBRARY_ROOM.value(seconds, 0.0).clamp(0.0, 1.0) as f32;
    let at = follow.from + (follow.to - follow.from) * progress;
    if (at - follow.to).abs() < 0.25 {
        follow.to
    } else {
        at
    }
}

pub fn room_moving(follow: Option<RoomFollow>, now: Instant) -> bool {
    follow.is_some_and(|follow| (room_at(follow, now) - follow.to).abs() > f32::EPSILON)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphInput {
    pub lead: f32,
    pub base: f32,
    pub window_w: f32,
    pub section: Section,
    pub profiles: usize,
    pub scale: f32,
    pub resting: bool,
    pub engaged: bool,
    pub still: bool,
    pub now: Instant,
}

thread_local! {
    static MORPH_RESIZES: Cell<u64> = const { Cell::new(0) };
}

pub fn morph(ui: &mut LibraryUi, input: MorphInput) -> Morph {
    let previous = ui.morph;
    if input.lead <= 0.0 {
        ui.room = None;
        ui.hold = None;
        ui.morph = Morph {
            base: input.base,
            section: input.section,
            ..Morph::default()
        };
        note_resize(previous.card, 0.0);
        return ui.morph;
    }
    let wanted = room_width(input.section, input.profiles, input.base, input.window_w);
    let resized = previous.section == input.section
        && ui
            .room
            .is_some_and(|follow| (follow.to - wanted).abs() > f32::EPSILON);
    let snap = input.still || previous.lead <= 0.0 || resized;
    let (room, follow) = follow_room(ui.room, wanted, input.now, snap);
    ui.room = follow;
    let live = growth(input.lead, room, input.base, input.scale);
    let full = growth(1.0, room, input.base, input.scale);
    let (shown, hold) = held_growth(
        ui.hold,
        input.engaged,
        previous.growth,
        input.lead,
        live,
        full,
    );
    ui.hold = hold;
    let live = quantized(shown, input.scale);
    let card = card_growth(MORPH_RESIZE, input.lead, input.resting, live, full);
    let page_hold = follow
        .filter(|follow| hold.is_none() && room_moving(Some(*follow), input.now))
        .map(|follow| committed_growth(follow, input.lead, input.base, input.scale))
        .filter(|held| *held < card);
    note_resize(previous.card, card);
    note_page_resize(previous.page_width(), page_width(card, page_hold));
    ui.morph = Morph {
        lead: input.lead,
        base: input.base,
        room,
        growth: live,
        card,
        page_hold,
        section: input.section,
    };
    ui.morph
}

pub fn committed_growth(follow: RoomFollow, lead: f32, base: f32, scale: f32) -> f32 {
    growth(lead, follow.from.min(follow.to), base, scale)
}

fn page_width(card: f32, page_hold: Option<f32>) -> f32 {
    page_hold.unwrap_or(card)
}

impl Morph {
    pub fn page_width(&self) -> f32 {
        page_width(self.card, self.page_hold)
    }
}

pub fn page_settling(was_held: bool, morph: Morph) -> bool {
    was_held || morph.page_hold.is_some()
}

pub fn held_native_page(page: Rect, morph: Morph) -> Rect {
    match morph.page_hold {
        Some(held) if held < morph.card => {
            Rect::new(page.x, page.y, page.w + (morph.card - held), page.h)
        }
        _ => page,
    }
}

pub fn held_growth(
    hold: Option<WidthHold>,
    engaged: bool,
    was: f32,
    lead: f32,
    live: f32,
    full: f32,
) -> (f32, Option<WidthHold>) {
    match (engaged, hold) {
        (true, Some(WidthHold::Held(width))) => (live.max(width), Some(WidthHold::Held(width))),
        (true, _) => (live.max(was), Some(WidthHold::Held(was))),
        (false, Some(WidthHold::Held(width))) if width > live => {
            (width, Some(WidthHold::Easing { width, lead }))
        }
        (false, Some(WidthHold::Easing { width, lead: from })) => {
            let eased = eased_width(width, from, lead, full).max(live);
            if lead <= 0.0 || lead >= 1.0 || (eased - live).abs() < 0.5 {
                (live, None)
            } else {
                (eased, Some(WidthHold::Easing { width, lead: from }))
            }
        }
        (false, _) => (live, None),
    }
}

fn eased_width(width: f32, from: f32, lead: f32, full: f32) -> f32 {
    if lead <= from {
        if from > 0.0 {
            width * lead.max(0.0) / from
        } else {
            0.0
        }
    } else if from < 1.0 {
        width + (full - width) * ((lead - from) / (1.0 - from)).min(1.0)
    } else {
        full
    }
}

fn note_resize(previous: f32, card: f32) {
    if previous != card {
        MORPH_RESIZES.with(|count| count.set(count.get() + 1));
        ardia_telemetry::counts::count("library_morph_resizes");
    }
}

pub fn morph_resizes() -> u64 {
    MORPH_RESIZES.with(Cell::get)
}

thread_local! {
    static PAGE_RESIZES: Cell<u64> = const { Cell::new(0) };
}

fn note_page_resize(previous: f32, width: f32) {
    if previous != width {
        PAGE_RESIZES.with(|count| count.set(count.get() + 1));
    }
}

pub fn page_resizes() -> u64 {
    PAGE_RESIZES.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_held_drag_keeps_the_width_it_started_with() {
        let (shown, hold) = held_growth(None, true, 100.0, 0.4, 40.0, 100.0);
        assert_eq!(shown, 100.0);
        assert_eq!(hold, Some(WidthHold::Held(100.0)));
        let (shown, _) = held_growth(hold, true, 100.0, 0.1, 10.0, 100.0);
        assert_eq!(shown, 100.0);
    }

    #[test]
    fn opening_from_shut_follows_the_finger() {
        let (shown, hold) = held_growth(None, true, 0.0, 0.3, 30.0, 100.0);
        assert_eq!(shown, 30.0);
        let (shown, _) = held_growth(hold, true, 0.0, 0.6, 60.0, 100.0);
        assert_eq!(shown, 60.0);
        let (shown, hold) = held_growth(hold, false, 60.0, 0.6, 60.0, 100.0);
        assert_eq!((shown, hold), (60.0, None));
    }

    #[test]
    fn after_the_lift_the_held_width_eases_with_the_settle_without_a_jump() {
        let (at_lift, hold) =
            held_growth(Some(WidthHold::Held(100.0)), false, 100.0, 0.4, 40.0, 100.0);
        assert_eq!(at_lift, 100.0);
        let mut widths = vec![at_lift];
        let mut hold = hold;
        for lead in [0.38, 0.3, 0.2, 0.1, 0.04, 0.0] {
            let (shown, next) = held_growth(hold, false, 0.0, lead, lead * 100.0, 100.0);
            widths.push(shown);
            hold = next;
        }
        assert!(widths.windows(2).all(|w| w[1] <= w[0]), "{widths:?}");
        assert!(widths.windows(2).all(|w| w[0] - w[1] <= 30.0), "{widths:?}");
        assert_eq!(widths.last(), Some(&0.0));
        assert_eq!(hold, None);
    }

    #[test]
    fn a_held_drag_that_springs_back_open_stays_open() {
        let hold = Some(WidthHold::Held(100.0));
        let (shown, hold) = held_growth(hold, false, 100.0, 0.8, 80.0, 100.0);
        assert_eq!(shown, 100.0);
        let (shown, hold) = held_growth(hold, false, 100.0, 1.0, 100.0, 100.0);
        assert_eq!((shown, hold), (100.0, None));
    }

    #[test]
    fn the_panel_is_at_least_the_sidebar_less_the_rail() {
        assert_eq!(panel_width(Section::Media, 3, 260.0, 1400.0), 264.0);
        assert_eq!(panel_width(Section::Media, 3, 400.0, 1400.0), 304.0);
        assert_eq!(room_width(Section::Media, 3, 260.0, 1400.0), 360.0);
    }

    #[test]
    fn profiles_want_room_for_every_card_but_leave_the_page_420() {
        assert_eq!(wanted_panel(Section::Profiles, 1), 264.0);
        assert_eq!(wanted_panel(Section::Profiles, 3), 3.0 * 196.0 + 58.0);
        assert_eq!(
            panel_width(Section::Profiles, 3, 260.0, 1000.0),
            1000.0 - 96.0 - 420.0
        );
        assert_eq!(panel_width(Section::Profiles, 3, 260.0, 3000.0), 646.0);
    }

    #[test]
    fn a_narrow_window_still_gets_the_minimum_panel() {
        assert_eq!(panel_width(Section::Media, 1, 180.0, 500.0), PANEL_MIN);
    }

    #[test]
    fn growth_is_whole_device_pixels_and_never_negative() {
        assert_eq!(growth(0.5, 360.0, 260.0, 2.0), 50.0);
        assert_eq!(growth(0.333, 360.0, 260.0, 2.0), 33.5);
        assert_eq!(growth(0.3333, 360.0, 260.0, 1.0), 33.0);
        assert_eq!(growth(1.4, 360.0, 260.0, 2.0), 100.0);
        assert_eq!(growth(0.5, 200.0, 260.0, 2.0), 0.0);
        assert_eq!(growth(-0.3, 360.0, 260.0, 2.0), 0.0);
    }

    #[test]
    fn a_settle_tail_stops_changing_the_width_before_the_pager_rests() {
        let mut widths = Vec::new();
        for step in 0..200 {
            let lead = 1.0 - (-(step as f32) / 12.0).exp();
            widths.push(growth(lead, 360.0, 260.0, 2.0));
        }
        let changes = widths.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(changes < 120, "{changes}");
        assert_eq!(widths.last(), Some(&100.0));
    }

    #[test]
    fn commit_at_rest_keeps_the_card_until_the_library_rests() {
        assert_eq!(
            card_growth(MorphResize::Live, 0.4, false, 40.0, 100.0),
            40.0
        );
        assert_eq!(
            card_growth(MorphResize::CommitAtRest, 0.4, false, 40.0, 100.0),
            0.0
        );
        assert_eq!(
            card_growth(MorphResize::CommitAtRest, 1.0, true, 100.0, 100.0),
            100.0
        );
    }

    #[test]
    fn the_library_and_sidebar_slide_as_one_strip_with_no_gap_between_them() {
        for trailing in [false, true] {
            for step in 0..=20 {
                let lead = step as f32 / 20.0;
                let shown = slide(lead, 360.0, trailing);
                let joint = if trailing {
                    shown.library - shown.sidebar
                } else {
                    shown.sidebar - shown.library
                };
                assert!((joint - 360.0).abs() < 1e-3, "lead {lead}: {shown:?}");
            }
        }
    }

    #[test]
    fn a_shut_library_waits_just_off_the_outer_edge_and_an_open_one_sits_at_rest() {
        assert_eq!(
            slide(0.0, 360.0, false),
            Slide {
                sidebar: 0.0,
                library: -360.0
            }
        );
        assert_eq!(
            slide(1.0, 360.0, false),
            Slide {
                sidebar: 360.0,
                library: 0.0
            }
        );
        assert_eq!(slide(0.0, 360.0, true).library, 360.0);
        assert_eq!(slide(1.0, 360.0, true).sidebar, -360.0);
    }

    #[test]
    fn an_overshooting_or_broken_lead_never_slides_past_the_ends() {
        assert_eq!(slide(1.4, 300.0, false), slide(1.0, 300.0, false));
        assert_eq!(slide(-0.3, 300.0, false), slide(0.0, 300.0, false));
        assert_eq!(slide(f32::NAN, 300.0, false), slide(0.0, 300.0, false));
        assert_eq!(slide(0.5, -10.0, false).sidebar, 0.0);
    }

    #[test]
    fn a_morph_resizes_only_when_the_whole_pixel_width_changes() {
        let now = Instant::now();
        let mut ui = LibraryUi::default();
        let input = |lead: f32| MorphInput {
            lead,
            base: 260.0,
            window_w: 1400.0,
            section: Section::Media,
            profiles: 2,
            scale: 2.0,
            resting: false,
            engaged: false,
            still: false,
            now,
        };
        let before = morph_resizes();
        let first = morph(&mut ui, input(0.5));
        assert_eq!(first.room, 360.0);
        assert_eq!(first.card, 50.0);
        morph(&mut ui, input(0.501));
        assert_eq!(
            morph_resizes() - before,
            1,
            "a sub-pixel step keeps the width"
        );
        morph(&mut ui, input(0.6));
        assert_eq!(morph_resizes() - before, 2);
        let closed = morph(&mut ui, input(0.0));
        assert_eq!(closed.card, 0.0);
        assert_eq!(ui.room, None);
        assert_eq!(morph_resizes() - before, 3);
    }

    #[test]
    fn the_room_springs_only_when_the_section_changes() {
        let now = Instant::now();
        let mut ui = LibraryUi::default();
        let mut input = MorphInput {
            lead: 1.0,
            base: 260.0,
            window_w: 1400.0,
            section: Section::Media,
            profiles: 3,
            scale: 2.0,
            resting: true,
            engaged: false,
            still: false,
            now,
        };
        assert_eq!(morph(&mut ui, input).room, 360.0);
        input.section = Section::Profiles;
        let springing = morph(&mut ui, input);
        assert_eq!(springing.room, 360.0);
        input.now = now + std::time::Duration::from_millis(80);
        let middle = morph(&mut ui, input).room;
        assert!(middle > 360.0 && middle < 742.0, "{middle}");
        input.now = now + std::time::Duration::from_secs(2);
        assert_eq!(morph(&mut ui, input).room, 96.0 + 646.0);
        input.window_w = 1000.0;
        assert_eq!(
            morph(&mut ui, input).room,
            96.0 + 484.0,
            "a window resize snaps"
        );
        input.section = Section::Media;
        input.still = true;
        assert_eq!(morph(&mut ui, input).room, 360.0, "Reduce Motion snaps");
    }

    fn sweep(ui: &mut LibraryUi, input: &mut MorphInput, from: Instant) -> Vec<Morph> {
        (0..240)
            .map(|frame| {
                input.now = from + Duration::from_micros(8_333 * frame);
                morph(ui, *input)
            })
            .collect()
    }

    fn page_left_and_right(shown: &Morph) -> (f32, f32) {
        let window_page = Rect::new(260.0 + shown.card, 0.0, 1400.0 - 260.0 - shown.card, 800.0);
        let native = held_native_page(window_page, *shown);
        (native.x, native.x + native.w)
    }

    #[test]
    fn a_section_switch_slides_the_page_with_the_panel_and_resizes_it_once_each_way() {
        let now = Instant::now();
        let mut ui = LibraryUi::default();
        let mut input = MorphInput {
            lead: 1.0,
            base: 260.0,
            window_w: 1400.0,
            section: Section::Media,
            profiles: 3,
            scale: 2.0,
            resting: true,
            engaged: false,
            still: false,
            now,
        };
        assert_eq!(morph(&mut ui, input).card, 100.0);
        for (section, from_card, to_card) in [
            (Section::Profiles, 100.0_f32, 482.0_f32),
            (Section::History, 482.0, 100.0),
        ] {
            let pages = page_resizes();
            input.section = section;
            let start = input.now;
            let frames = sweep(&mut ui, &mut input, start);
            let edges: Vec<f32> = frames.iter().map(|shown| shown.card).collect();
            assert!(edges.windows(2).filter(|pair| pair[0] != pair[1]).count() > 10);
            assert!(edges.iter().all(|card| *card >= from_card.min(to_card)));
            assert!(edges.iter().all(|card| *card <= from_card.max(to_card)));
            for shown in &frames {
                let (left, right) = page_left_and_right(shown);
                assert_eq!(left, 260.0 + shown.card, "the page edge meets the panel");
                assert!(right >= 1400.0, "the page always reaches the window edge");
            }
            let settled = frames
                .iter()
                .position(|shown| shown.page_hold.is_none() && shown.card == to_card)
                .unwrap_or(frames.len());
            assert!(settled > 0 && settled < frames.len());
            assert!(
                page_settling(frames[settled - 1].page_hold.is_some(), frames[settled]),
                "the frame that commits the page width asks for one more frame"
            );
            assert!(!page_settling(false, frames[settled]));
            let last = frames.last().copied().unwrap_or_default();
            assert_eq!(last.card, to_card);
            assert_eq!(last.page_hold, None);
            assert_eq!(page_left_and_right(&last), (260.0 + to_card, 1400.0));
            assert_eq!(
                page_resizes() - pages,
                1,
                "the engine page changes size once per switch"
            );
        }
    }

    #[test]
    fn the_room_springs_to_a_new_section_and_snaps_when_asked() {
        let now = Instant::now();
        let (first, follow) = follow_room(None, 360.0, now, false);
        assert_eq!(first, 360.0);
        let (start, follow) = follow_room(follow, 700.0, now, false);
        assert_eq!(start, 360.0);
        assert!(room_moving(follow, now + Duration::from_millis(50)));
        let middle = room_at(follow.expect("following"), now + Duration::from_millis(80));
        assert!(middle > 360.0 && middle < 700.0, "{middle}");
        assert_eq!(
            room_at(follow.expect("following"), now + Duration::from_secs(2)),
            700.0
        );
        let (snapped, _) = follow_room(follow, 360.0, now, true);
        assert_eq!(snapped, 360.0);
    }
}
