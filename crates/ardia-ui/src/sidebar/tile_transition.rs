mod paint;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ardia_state::settings::SelectedTopApp;
use ardia_theme::motion::CubicBezier;

use crate::sidebar::folders::TileCell;
use crate::sidebar::motion_clock;
use crate::sidebar::pinned_grid::{GridFit, TileLook, TileStyle, icon_theme};
use crate::sidebar::strip_layout::{
    ITEM_HEIGHT, PINNED_CELL, PINNED_FACE_INSET, PINNED_SPACING, pinned_face_radius,
};
use crate::window::chrome::Chrome;
use ardia_state::TabId;

pub use paint::{
    FEATHER, FILL_BODY_SHIFT, Frame, Phase, Settle, Sweep, TileEffect, TileSwatch, blend_glyphs,
    directional, layers, mix, settled, sidebar_frame, stop_offsets, tile_layers,
};

const SHORTEST_MS: f32 = 180.0;
const PER_CELL_MS: f32 = 20.0;
const LONGEST_EXTRA_MS: f32 = 40.0;
const DRAIN_SHARE: f32 = 0.55;
const FILL_DELAY_SHARE: f32 = 0.12;
const FADE_OUT_MS: u64 = 110;
const FADE_IN_MS: u64 = 120;
const MEMBER_SWAP_MS: u64 = 150;
const SHORTEST_RETARGET_DRAIN_MS: f32 = 35.0;
const SHORTEST_REVERSE_FILL_MS: f32 = 40.0;
const DEEPEST_RESUME: f32 = 0.92;
const MAX_DRAINING: usize = 3;
const VISIBLE_FILL: f32 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Sidebar,
    Strip,
}

pub type LookKey = (bool, bool, bool, SelectedTopApp);

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub key: String,
    pub tab: String,
    pub center: [f32; 2],
    pub swatch: Option<TileSwatch>,
}

#[derive(Clone, Debug, PartialEq)]
struct Run {
    key: String,
    phase: Phase,
    u: [f32; 2],
    from: TileSwatch,
    to: TileSwatch,
    started: Instant,
    delay: Duration,
    span: Duration,
    start: f32,
}

impl Run {
    fn raw(&self, now: Instant) -> f32 {
        let ran = now.saturating_duration_since(self.started + self.delay);
        (ran.as_secs_f32() / self.span.as_secs_f32().max(f32::EPSILON)).clamp(0.0, 1.0)
    }

    fn progress(&self, now: Instant) -> f32 {
        let curve = match self.phase {
            Phase::Drain => CubicBezier::EASE_OUT_CUBIC,
            Phase::Fill => CubicBezier::EMIL_EASE_OUT,
        };
        self.start + (1.0 - self.start) * curve.ease(f64::from(self.raw(now))) as f32
    }

    fn done(&self, now: Instant) -> bool {
        now >= self.started + self.delay + self.span
    }

    fn effect(&self, now: Instant) -> TileEffect {
        TileEffect {
            phase: self.phase,
            u: self.u,
            progress: self.progress(now),
            from: self.from,
            to: self.to,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Track {
    look: Option<LookKey>,
    last: Option<Seen>,
    runs: Vec<Run>,
}

fn millis(ms: f32) -> Duration {
    Duration::from_secs_f32(ms.max(0.0) / 1000.0)
}

pub fn total_ms(u_cells: f32) -> f32 {
    SHORTEST_MS + ((u_cells - 1.0).max(0.0) * PER_CELL_MS).min(LONGEST_EXTRA_MS)
}

impl Track {
    pub fn step(
        &mut self,
        look: LookKey,
        next: Option<Seen>,
        spot: &dyn Fn(&str) -> Option<[f32; 2]>,
        pitch: [f32; 2],
        calm: bool,
        now: Instant,
    ) -> bool {
        let prev = std::mem::replace(&mut self.last, next.clone());
        let fresh = self.look.replace(look) != Some(look);
        self.runs.retain(|run| !run.done(now));
        if fresh || calm {
            self.runs.clear();
            return false;
        }
        match (prev, next) {
            (Some(a), Some(b)) if a.key == b.key => {
                if let (true, Some(from), Some(to)) = (a.tab != b.tab, a.swatch, b.swatch) {
                    self.forget(&b.key);
                    self.push_flat(&b.key, Phase::Fill, from, to, MEMBER_SWAP_MS, now);
                }
            }
            (Some(a), Some(b)) => match spot(&a.key) {
                Some(at) => self.retarget(&a, at, &b, pitch, now),
                None => self.fade_in(&b, now),
            },
            (Some(a), None) => {
                if let (Some(_), Some(from)) = (spot(&a.key), self.shown(&a, now)) {
                    self.forget(&a.key);
                    self.push_flat(&a.key, Phase::Drain, from, from.cleared(), FADE_OUT_MS, now);
                }
            }
            (None, Some(b)) => self.fade_in(&b, now),
            (None, None) => {}
        }
        self.moving(now)
    }

    fn shown(&self, seen: &Seen, now: Instant) -> Option<TileSwatch> {
        let swatch = seen.swatch?;
        Some(
            self.runs
                .iter()
                .find(|run| run.key == seen.key && run.phase == Phase::Fill)
                .map_or(swatch, |run| {
                    let p = run.progress(now);
                    run.from
                        .toward(run.to, FILL_BODY_SHIFT + (1.0 - FILL_BODY_SHIFT) * p)
                }),
        )
    }

    fn fade_in(&mut self, b: &Seen, now: Instant) {
        if let Some(to) = b.swatch {
            self.forget(&b.key);
            self.push_flat(&b.key, Phase::Fill, to.cleared(), to, FADE_IN_MS, now);
        }
    }

    fn forget(&mut self, key: &str) {
        self.runs.retain(|run| run.key != key);
    }

    fn take(&mut self, key: &str, phase: Phase) -> Option<Run> {
        let at = self
            .runs
            .iter()
            .position(|run| run.key == key && run.phase == phase)?;
        Some(self.runs.remove(at))
    }

    fn push_flat(
        &mut self,
        key: &str,
        phase: Phase,
        from: TileSwatch,
        to: TileSwatch,
        ms: u64,
        now: Instant,
    ) {
        self.runs.push(Run {
            key: key.to_owned(),
            phase,
            u: [0.0, 0.0],
            from,
            to,
            started: now,
            delay: Duration::ZERO,
            span: Duration::from_millis(ms),
            start: 0.0,
        });
    }

    fn retarget(&mut self, a: &Seen, at: [f32; 2], b: &Seen, pitch: [f32; 2], now: Instant) {
        let delta = [b.center[0] - at[0], b.center[1] - at[1]];
        let length = delta[0].hypot(delta[1]);
        if length <= f32::EPSILON {
            self.fade_in(b, now);
            return;
        }
        let u = [delta[0] / length, delta[1] / length];
        let cells = (delta[0] / pitch[0].max(1.0)).hypot(delta[1] / pitch[1].max(1.0));
        let total = total_ms(cells);
        let drain_ms = total * DRAIN_SHARE;
        let mut delay_ms = total * FILL_DELAY_SHARE;
        let fill_ms = total - delay_ms;
        let outgoing = self.shown(a, now);
        let filling = self.take(&a.key, Phase::Fill);
        self.forget(&a.key);
        let a_shown = filling.as_ref().map_or(1.0, |run| run.progress(now));
        if let Some(from) = outgoing.filter(|_| a_shown > VISIBLE_FILL) {
            let start = if filling.is_some() {
                (1.0 - a_shown).clamp(0.0, DEEPEST_RESUME)
            } else {
                0.0
            };
            let ms = if filling.is_some() {
                (drain_ms * a_shown).max(SHORTEST_RETARGET_DRAIN_MS)
            } else {
                drain_ms
            };
            self.runs.push(Run {
                key: a.key.clone(),
                phase: Phase::Drain,
                u,
                from,
                to: b.swatch.unwrap_or(from),
                started: now,
                delay: Duration::ZERO,
                span: millis(ms),
                start,
            });
        }
        if filling.is_some() {
            delay_ms *= a_shown;
        }
        let draining = self.take(&b.key, Phase::Drain);
        self.forget(&b.key);
        if let Some(to) = b.swatch {
            let from = outgoing.unwrap_or(to);
            let (start, delay, span) = match draining {
                Some(run) => {
                    let drained = run.progress(now);
                    (
                        (1.0 - drained).clamp(0.0, DEEPEST_RESUME),
                        Duration::ZERO,
                        millis((fill_ms * drained).max(SHORTEST_REVERSE_FILL_MS)),
                    )
                }
                None => (0.0, millis(delay_ms), millis(fill_ms)),
            };
            self.runs.push(Run {
                key: b.key.clone(),
                phase: Phase::Fill,
                u,
                from,
                to,
                started: now,
                delay,
                span,
                start,
            });
        }
        while self
            .runs
            .iter()
            .filter(|run| run.phase == Phase::Drain)
            .count()
            > MAX_DRAINING
        {
            if let Some(at) = self.runs.iter().position(|run| run.phase == Phase::Drain) {
                self.runs.remove(at);
            }
        }
    }

    pub fn effect(&self, key: &str, now: Instant) -> Option<TileEffect> {
        self.runs
            .iter()
            .rev()
            .find(|run| run.key == key && !run.done(now))
            .map(|run| run.effect(now))
    }

    pub fn moving(&self, now: Instant) -> bool {
        self.runs.iter().any(|run| !run.done(now))
    }
}

crate::window::forget::window_state! {
    static TRACKS: HashMap<String, Track>;
}

fn track_prefix(window: &str, surface: Surface) -> String {
    format!("{window}:{surface:?}:")
}

pub fn track_key(window: &str, surface: Surface, profile: &str) -> String {
    format!("{}{profile}", track_prefix(window, surface))
}

pub fn step(
    owner: &str,
    look: LookKey,
    next: Option<Seen>,
    spot: &dyn Fn(&str) -> Option<[f32; 2]>,
    pitch: [f32; 2],
    allow: bool,
) -> bool {
    let calm = motion_clock::still() || !allow;
    let now = motion_clock::now();
    TRACKS.with_borrow_mut(|tracks| {
        tracks
            .entry(owner.to_owned())
            .or_default()
            .step(look, next, spot, pitch, calm, now)
    })
}

pub fn effect(window: &str, surface: Surface, key: &str) -> Option<TileEffect> {
    let prefix = track_prefix(window, surface);
    let now = motion_clock::now();
    TRACKS.with_borrow(|tracks| {
        tracks
            .iter()
            .filter(|(owner, _)| owner.starts_with(&prefix))
            .find_map(|(_, track)| track.effect(key, now))
    })
}

pub fn in_motion(window: &str) -> bool {
    let now = motion_clock::now();
    TRACKS.with_borrow(|tracks| {
        tracks
            .iter()
            .any(|(owner, track)| crate::window::forget::owns(owner, window) && track.moving(now))
    })
}

pub(crate) fn look_key(c: &Chrome, style: TileStyle) -> LookKey {
    (c.look.dark, c.look.glass, style.quiet, style.mode)
}

pub fn tile_effect(
    c: &Chrome,
    tab: &ardia_state::tabs::Tab,
    folder: Option<&ardia_state::model::TileFolder>,
) -> Option<TileEffect> {
    let key = folder.map_or_else(
        || tab.id.as_str().to_owned(),
        |folder| format!("folder:{}", folder.id),
    );
    effect(c.window.id.as_str(), Surface::Sidebar, &key)
}

pub fn cell_key(cell: &TileCell) -> String {
    match cell {
        TileCell::Tab(tab) => tab.id.as_str().to_owned(),
        TileCell::Folder { folder, .. } => format!("folder:{}", folder.id),
    }
}

pub fn grid_step(
    c: &Chrome,
    profile: &str,
    cells: &[Option<&TileCell>],
    fit: GridFit,
    allow: bool,
) -> bool {
    let columns = fit.columns.max(1);
    let pitch = [fit.width + fit.gap, fit.height + fit.gap];
    let center = |index: usize| {
        [
            (index % columns) as f32 * pitch[0] + fit.width * 0.5,
            (index / columns) as f32 * pitch[1] + fit.height * 0.5,
        ]
    };
    let splits: Vec<Option<ardia_state::SplitId>> = cells
        .iter()
        .map(|cell| match cell {
            Some(TileCell::Tab(tab)) => c.state.split_of(tab.id.as_str()).map(|s| s.id.clone()),
            _ => None,
        })
        .collect();
    let runs = crate::sidebar::pinned_split::split_runs(&splits, columns);
    let style = TileStyle::of(c);
    let next = cells.iter().enumerate().find_map(|(index, cell)| {
        let cell = (*cell)?;
        let tab = match cell {
            TileCell::Tab(tab) => c.is_active(&tab.id).then(|| tab.clone()),
            TileCell::Folder { members, .. } => {
                crate::sidebar::folders::shown_folder_tab(c, members)
            }
        }?;
        let joined = runs.iter().any(|run| run.contains(&index));
        Some(Seen {
            key: cell_key(cell),
            tab: tab.id.as_str().to_owned(),
            center: center(index),
            swatch: (!joined).then(|| TileSwatch::of(icon_theme(c, &tab), c.look, style)),
        })
    });
    let keys: HashMap<String, usize> = cells
        .iter()
        .enumerate()
        .filter_map(|(index, cell)| cell.map(|cell| (cell_key(cell), index)))
        .collect();
    let moving = step(
        &track_key(c.window.id.as_str(), Surface::Sidebar, profile),
        look_key(c, style),
        next,
        &|key| keys.get(key).map(|index| center(*index)),
        pitch,
        allow,
    );
    if moving {
        crate::window::parts::note_building_activity();
    }
    moving
}

pub fn strip_frame() -> Frame {
    Frame {
        width: PINNED_CELL - PINNED_FACE_INSET * 2.0,
        height: ITEM_HEIGHT - 1.0 - PINNED_FACE_INSET * 2.0,
        radius: pinned_face_radius(),
    }
}

fn strip_swatch(c: &Chrome, tab: &ardia_state::tabs::Tab, ring: f32) -> TileSwatch {
    if !c.look.glass {
        return TileSwatch::flat(TileLook {
            fill: c.p.pinned_selected_fill,
            ring: None,
            inner: None,
            white_glyph: false,
        });
    }
    let style = TileStyle {
        quiet: false,
        ..TileStyle::of(c)
    };
    let mut swatch = TileSwatch::of(icon_theme(c, tab), c.look, style);
    swatch.look.ring = swatch
        .look
        .ring
        .filter(|_| ring > 0.0)
        .map(|(color, _)| (color, ring));
    swatch
}

pub fn strip_step(c: &Chrome, ids: &[TabId], cells: &[Vec<TabId>], ring: f32) -> bool {
    let window = c.window.id.as_str();
    let pitch = PINNED_CELL + PINNED_SPACING;
    let center = |index: usize| [index as f32 * pitch + PINNED_CELL * 0.5, 0.0];
    let next = c.active.and_then(|active| {
        let index = cells
            .iter()
            .position(|members| members.contains(&active.id))?;
        Some(Seen {
            key: ids.get(index)?.as_str().to_owned(),
            tab: active.id.as_str().to_owned(),
            center: center(index),
            swatch: Some(strip_swatch(c, active, ring)),
        })
    });
    let style = TileStyle {
        quiet: false,
        ..TileStyle::of(c)
    };
    let moving = step(
        &track_key(window, Surface::Strip, c.window.profile_id.as_str()),
        look_key(c, style),
        next,
        &|key| ids.iter().position(|id| id.as_str() == key).map(center),
        [pitch, ITEM_HEIGHT],
        !crate::sidebar::dock_drag::active(window),
    );
    if moving {
        crate::window::parts::note_building_activity();
    }
    moving
}

#[cfg(test)]
mod tests;
