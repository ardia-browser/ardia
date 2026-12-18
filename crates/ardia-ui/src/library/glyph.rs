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

#[derive(Clone)]
struct Piece {
    image: Arc<RenderImage>,
    mask: (f32, f32),
    top: f32,
    size: (f32, f32),
    ink: Option<(f32, f32, f32, f32)>,
}

const WHOLE: u8 = u8::MAX;

type PieceKey = (&'static str, u8, SymbolWeight, u32, u32);
type FallbackKey = (Icon, u32, bool, u32);

const PIECE_LIMIT: usize = 512;

thread_local! {
    static PIECES: RefCell<HashMap<PieceKey, Option<Piece>>> = RefCell::new(HashMap::new());
    static FALLBACKS: RefCell<HashMap<FallbackKey, Option<Arc<SymbolMask>>>> =
        RefCell::new(HashMap::new());
}

fn hundredths(value: f32) -> u32 {
    (value.clamp(0.0, 4096.0) * 100.0).round() as u32
}

fn bold(weight: SymbolWeight) -> bool {
    matches!(weight, SymbolWeight::Semibold | SymbolWeight::Bold)
}

pub fn svg_elements(svg: &str) -> Option<(&str, Vec<&str>)> {
    let open_end = svg.find('>')? + 1;
    let close = svg.rfind("</svg>")?;
    let body = svg.get(open_end..close)?;
    let mut elements = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    let mut at = 0;
    while let Some(offset) = body[at..].find('<') {
        let open = at + offset;
        let end = open + body[open..].find('>')? + 1;
        let tag = &body[open..end];
        if tag.starts_with("</") {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                elements.push(&body[start?..end]);
                start = None;
            }
        } else if tag.ends_with("/>") {
            if depth == 0 {
                elements.push(tag);
            }
        } else {
            if depth == 0 {
                start = Some(open);
            }
            depth += 1;
        }
        at = end;
    }
    (depth == 0).then_some((&svg[..open_end], elements))
}

pub fn fallback_svg(icon: Icon, bold: bool, elements: Option<&[usize]>) -> Option<String> {
    let svg = icon.svg();
    let svg = match elements {
        None => svg.to_owned(),
        Some(chosen) => {
            let (head, all) = svg_elements(svg)?;
            let mut picked = String::from(head);
            for index in chosen {
                picked.push_str(all.get(*index)?);
            }
            picked.push_str("</svg>");
            picked
        }
    };
    Some(if bold {
        svg.replacen("stroke-width=\"1.4\"", "stroke-width=\"1.75\"", 1)
    } else {
        svg
    })
}

pub fn fallback_mask(icon: Icon, side: f32, bold: bool, scale: f32) -> Option<Arc<SymbolMask>> {
    let key = (icon, hundredths(side), bold, hundredths(scale));
    if let Some(found) = FALLBACKS.with(|cell| cell.borrow().get(&key).cloned()) {
        return found;
    }
    let drawn = raster_svg(&fallback_svg(icon, bold, None)?, side, scale);
    FALLBACKS.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.len() >= PIECE_LIMIT {
            cache.clear();
        }
        cache.insert(key, drawn.clone());
    });
    drawn
}

fn raster_svg(svg: &str, side: f32, scale: f32) -> Option<Arc<SymbolMask>> {
    if !(side.is_finite() && scale.is_finite() && side > 0.0 && scale > 0.0) {
        return None;
    }
    let pixels = (side * scale).round().clamp(1.0, 1024.0) as u32;
    let tree = usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pixels, pixels)?;
    let tree_size = tree.size();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(
            pixels as f32 / tree_size.width(),
            pixels as f32 / tree_size.height(),
        ),
        &mut pixmap.as_mut(),
    );
    let alpha: Vec<u8> = pixmap.pixels().iter().map(|pixel| pixel.alpha()).collect();
    alpha.iter().any(|value| *value > 0).then(|| {
        Arc::new(SymbolMask {
            pixels_wide: pixels,
            pixels_high: pixels,
            alpha,
            width: pixels as f32 / scale,
            height: pixels as f32 / scale,
            ink_offset: (0.0, 0.0),
        })
    })
}

pub fn split_row(mask: &SymbolMask, scale: f32) -> u32 {
    ((mask.height / 2.0 + BOX_SPLIT) * scale)
        .round()
        .clamp(0.0, mask.pixels_high as f32) as u32
}

pub fn band_row(mask: &SymbolMask) -> u32 {
    let wide = mask.pixels_wide as usize;
    let inked = |row: usize| {
        mask.alpha[row * wide..(row + 1) * wide]
            .iter()
            .any(|value| *value > 24)
    };
    let high = mask.pixels_high as usize;
    let first = (0..high).find(|row| inked(*row)).unwrap_or(0);
    let gap = (first..high).find(|row| !inked(*row)).unwrap_or(high);
    gap as u32
}

pub fn rows_of(mask: &SymbolMask, scale: f32, cut: Cut) -> (u32, u32) {
    match cut {
        Cut::Above => (0, split_row(mask, scale)),
        Cut::Below => (split_row(mask, scale), mask.pixels_high),
        Cut::BandAbove => (0, band_row(mask)),
        Cut::BandBelow => (band_row(mask), mask.pixels_high),
        Cut::Whole | Cut::Layer(_) | Cut::Elements(_) => (0, mask.pixels_high),
    }
}

fn ink_of(mask: &SymbolMask, from: u32, to: u32, scale: f32) -> Option<(f32, f32, f32, f32)> {
    let wide = mask.pixels_wide as usize;
    let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
    for row in from as usize..to as usize {
        for (column, value) in mask.alpha[row * wide..(row + 1) * wide].iter().enumerate() {
            if *value > 127 {
                left = left.min(column);
                right = right.max(column + 1);
                top = top.min(row);
                bottom = bottom.max(row + 1);
            }
        }
    }
    (left != usize::MAX).then(|| {
        (
            left as f32 / scale,
            top as f32 / scale,
            right as f32 / scale,
            bottom as f32 / scale,
        )
    })
}

fn piece_from(mask: &SymbolMask, scale: f32, cut: Cut) -> Option<Piece> {
    let (from, to) = rows_of(mask, scale, cut);
    if to <= from {
        return None;
    }
    let wide = mask.pixels_wide as usize;
    let rows = &mask.alpha[from as usize * wide..to as usize * wide];
    let mut pixels = Vec::with_capacity(rows.len() * 4);
    for &coverage in rows {
        pixels.extend_from_slice(&[255, 255, 255, coverage]);
    }
    let buffer = RgbaImage::from_raw(mask.pixels_wide, to - from, pixels)?;
    Some(Piece {
        image: Arc::new(RenderImage::new([Frame::new(buffer)])),
        mask: (mask.width, mask.height),
        top: from as f32 / scale,
        size: (mask.pixels_wide as f32 / scale, (to - from) as f32 / scale),
        ink: ink_of(mask, from, to, scale),
    })
}

fn raster(mark: Mark, point: f32, weight: SymbolWeight, scale: f32, cut: Cut) -> Option<Piece> {
    let name = drawn_symbol_name(mark.symbol);
    let raster = SymbolRaster {
        name: &name,
        point_size: point,
        weight,
        scale,
    };
    if let Some(whole) = cached_symbol_mask(&raster, 1.0) {
        return match cut {
            Cut::Layer(index) => cached_symbol_layer_mask(&raster, index)
                .and_then(|layer| piece_from(&layer, scale, Cut::Whole)),
            _ => piece_from(&whole, scale, cut),
        };
    }
    let side = point * FALLBACK_SHARE;
    match cut {
        Cut::Elements(elements) => {
            let svg = fallback_svg(mark.fallback, bold(weight), Some(elements))?;
            raster_svg(&svg, side, scale).and_then(|mask| piece_from(&mask, scale, Cut::Whole))
        }
        _ => fallback_mask(mark.fallback, side, bold(weight), scale)
            .and_then(|mask| piece_from(&mask, scale, cut)),
    }
}

fn piece_of(mark: Mark, index: u8, point: f32, weight: SymbolWeight, scale: f32) -> Option<Piece> {
    let key = (
        mark.symbol,
        index,
        weight,
        hundredths(point),
        hundredths(scale),
    );
    if let Some(found) = PIECES.with(|cell| cell.borrow().get(&key).cloned()) {
        return found;
    }
    let symbol_side = cached_symbol_mask(
        &SymbolRaster {
            name: &drawn_symbol_name(mark.symbol),
            point_size: point,
            weight,
            scale,
        },
        1.0,
    )
    .is_some();
    let cut = match mark.layers.get(usize::from(index)) {
        None => Cut::Whole,
        Some(layer) if symbol_side => layer.symbol,
        Some(layer) => layer.fallback,
    };
    let piece = raster(mark, point, weight, scale, cut);
    PIECES.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.len() >= PIECE_LIMIT {
            cache.clear();
        }
        cache.insert(key, piece.clone());
    });
    piece
}

pub const RAIL_MARKS: [Mark; 4] = [MEDIA, DOWNLOADS, PROFILES, HISTORY];
pub const FOOTER_MARKS: [Mark; 4] = [DOWNLOADS, ARCHIVE, FINISHED, BLOCKED];

pub fn warm_masks(marks: &[Mark], point: f32, weights: &[SymbolWeight], scale: f32) -> usize {
    let mut drawn = 0;
    for mark in marks {
        for weight in weights {
            let name = drawn_symbol_name(mark.symbol);
            let raster = SymbolRaster {
                name: &name,
                point_size: point,
                weight: *weight,
                scale,
            };
            if cached_symbol_mask(&raster, 1.0).is_none() {
                continue;
            }
            drawn += 1;
            for layer in mark.layers {
                if let Cut::Layer(index) = layer.symbol
                    && cached_symbol_layer_mask(&raster, index).is_some()
                {
                    drawn += 1;
                }
            }
        }
    }
    drawn
}

static WARMED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

pub fn warm_library(scale: f32, rail_point: f32, footer_point: f32) {
    let key = hundredths(scale);
    {
        let Ok(mut warmed) = WARMED.lock() else {
            return;
        };
        if warmed.contains(&key) {
            return;
        }
        warmed.push(key);
    }
    let _ = std::thread::Builder::new()
        .name("ardia-library-warm".into())
        .spawn(move || {
            warm_masks(&FOOTER_MARKS, footer_point, &[SymbolWeight::Regular], scale);
            warm_masks(
                &RAIL_MARKS,
                rail_point,
                &[SymbolWeight::Regular, SymbolWeight::Semibold],
                scale,
            );
        });
}

#[derive(IntoElement)]
pub struct Warm {
    pub rail_point: f32,
    pub footer_point: f32,
}

impl RenderOnce for Warm {
    fn render(self, window: &mut gpui::Window, _: &mut gpui::App) -> impl IntoElement {
        warm_library(window.scale_factor(), self.rail_point, self.footer_point);
        gpui::div().absolute()
    }
}

pub fn resolves(mark: Mark, point: f32, scale: f32) -> bool {
    piece_of(mark, WHOLE, point, SymbolWeight::Regular, scale).is_some()
}

pub fn resolves_in_layers(mark: Mark, point: f32, scale: f32) -> bool {
    (0..mark.layers.len() as u8)
        .all(|index| piece_of(mark, index, point, SymbolWeight::Regular, scale).is_some())
}

fn snap(value: f32, scale: f32) -> f32 {
    (value * scale).round() / scale
}

fn origin_of(frame: Bounds<Pixels>, piece: &Piece, scale: f32) -> (f32, f32) {
    let center = frame.center();
    (
        snap(f32::from(center.x) - piece.mask.0 / 2.0, scale),
        snap(f32::from(center.y) - piece.mask.1 / 2.0, scale),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Ink {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Ink {
    fn of(piece: &Piece, origin: (f32, f32)) -> Option<Ink> {
        let (left, top, right, bottom) = piece.ink?;
        let down = origin.1 + piece.top;
        Some(Ink {
            left: origin.0 + left,
            top: down + top,
            right: origin.0 + right,
            bottom: down + bottom,
        })
    }

    fn union(self, other: Ink) -> Ink {
        Ink {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn ring_centre(self) -> (f32, f32) {
        let radius = (self.bottom - self.top) / 2.0;
        (self.right - radius, (self.top + self.bottom) / 2.0)
    }

    fn centre(self) -> (f32, f32) {
        (
            (self.left + self.right) / 2.0,
            (self.top + self.bottom) / 2.0,
        )
    }

    fn base(self) -> (f32, f32) {
        ((self.left + self.right) / 2.0, self.bottom)
    }

    fn anchor(self, pivot: Pivot) -> (f32, f32) {
        match pivot {
            Pivot::Centre => self.centre(),
            Pivot::Base => self.base(),
        }
    }
}

fn paint_piece(
    frame: Bounds<Pixels>,
    piece: &Piece,
    pose: Pose,
    pivot: (f32, f32),
    color: Hsla,
    window: &mut gpui::Window,
) {
    let scale = window.scale_factor();
    let (left, top) = origin_of(frame, piece, scale);
    let at = Bounds {
        origin: point(
            gpui::px(left + pose.shift.0),
            gpui::px(top + piece.top + pose.shift.1),
        ),
        size: size(gpui::px(piece.size.0), gpui::px(piece.size.1)),
    };
    let pivot = point(
        gpui::px(pivot.0 + pose.shift.0),
        gpui::px(pivot.1 + pose.shift.1),
    );
    window.with_transform(
        pivot,
        pose.scale.max(0.01),
        radians(pose.turn.to_radians()),
        |window| {
            let painted = window.paint_image_mask(
                at,
                piece.image.clone(),
                0,
                TransformationMatrix::unit(),
                color,
            );
            if let Err(error) = painted {
                log::debug!("library glyph failed to paint: {error}");
            }
        },
    );
}

const MOST_LAYERS: usize = 4;

fn paint(frame: Bounds<Pixels>, shown: &Shown, window: &mut gpui::Window) {
    let Shown {
        mark,
        point: point_size,
        weight,
        color,
        bounce,
        lid,
        family,
    } = *shown;
    let opacity = family.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 || family.scale <= 0.0 || color.a <= 0.0 {
        return;
    }
    let color = color.opacity(opacity);
    let scale = window.scale_factor();
    let middle = frame.center();
    let middle = (f32::from(middle.x), f32::from(middle.y));
    let count = mark.layers.len().min(MOST_LAYERS);
    let pieces: [Option<Piece>; MOST_LAYERS] = std::array::from_fn(|index| {
        (index < count)
            .then(|| piece_of(mark, index as u8, point_size, weight, scale))
            .flatten()
    });
    let layered = count > 0 && pieces[..count].iter().all(Option::is_some);
    if !layered {
        let Some(piece) = piece_of(mark, WHOLE, point_size, weight, scale) else {
            return;
        };
        let ink = Ink::of(&piece, origin_of(frame, &piece, scale));
        let centre = ink.map_or(middle, Ink::centre);
        let anchor = ink.map_or(middle, |ink| ink.anchor(mark.pivot));
        let pose = Pose {
            scale: bounce.map_or(1.0, |kick| kick.scale(0)),
            ..Pose::REST
        };
        with_family(window, centre, family.scale, |window| {
            paint_piece(frame, &piece, pose, anchor, color, window);
        });
        return;
    }
    let ink = pieces
        .iter()
        .flatten()
        .filter_map(|piece| Ink::of(piece, origin_of(frame, piece, scale)))
        .reduce(Ink::union);
    let centre = ink.map_or(middle, Ink::centre);
    let anchor = ink.map_or(middle, |ink| ink.anchor(mark.pivot));
    let lead_top = mark
        .layers
        .iter()
        .zip(pieces.iter().flatten())
        .find(|(layer, _)| layer.motion.bounces() && layer.order == 0)
        .and_then(|(_, piece)| Ink::of(piece, origin_of(frame, piece, scale)))
        .map_or(anchor.1, |ink| ink.top);
    let lead_scale = bounce.map_or(1.0, |kick| kick.scale(0));
    let anchor = mark
        .layers
        .iter()
        .zip(pieces.iter().flatten())
        .find(|(layer, _)| layer.motion == Motion::BounceSpin)
        .and_then(|(_, piece)| Ink::of(piece, origin_of(frame, piece, scale)))
        .map_or(anchor, Ink::ring_centre);
    with_family(window, centre, family.scale, |window| {
        for (layer, piece) in mark.layers.iter().zip(pieces.iter().flatten()) {
            let own = Ink::of(piece, origin_of(frame, piece, scale));
            let mut pose = pose_of(layer, bounce, lid);
            let pivot = match (layer.motion, mark.pivot) {
                (Motion::Lid, _) => own.map_or(anchor, Ink::base),
                (Motion::Bounce, Pivot::Base) if layer.order > 0 => {
                    pose.shift.1 += ride(lead_top, anchor.1, lead_scale);
                    own.map_or(anchor, Ink::base)
                }
                (Motion::Still | Motion::Bounce | Motion::BounceSpin | Motion::BounceDrop, _) => {
                    anchor
                }
            };
            paint_piece(frame, piece, pose, pivot, color, window);
        }
    });
}

fn ride(lead_top: f32, base: f32, lead_scale: f32) -> f32 {
    (lead_top - base) * (lead_scale - 1.0)
}

fn with_family(
    window: &mut gpui::Window,
    centre: (f32, f32),
    scale: f32,
    paint: impl FnOnce(&mut gpui::Window),
) {
    let centre = point(gpui::px(centre.0), gpui::px(centre.1));
    window.with_transform(centre, scale, radians(0.0), paint);
}

pub fn layered(frame: f32, shown: Shown) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint(bounds, &shown, window),
    )
    .absolute()
    .left_0()
    .top_0()
    .size(px(frame))
    .into_any_element()
}

pub fn glyph(frame: f32, shown: Shown) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint(bounds, &shown, window),
    )
    .flex_none()
    .size(px(frame))
    .into_any_element()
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
