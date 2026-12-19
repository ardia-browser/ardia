use super::*;

#[derive(Clone)]
pub(super) struct Piece {
    pub(super) image: Arc<RenderImage>,
    pub(super) mask: (f32, f32),
    pub(super) top: f32,
    pub(super) size: (f32, f32),
    pub(super) ink: Option<(f32, f32, f32, f32)>,
}

pub(super) const WHOLE: u8 = u8::MAX;

type PieceKey = (&'static str, u8, SymbolWeight, u32, u32);
type FallbackKey = (Icon, u32, bool, u32);

const PIECE_LIMIT: usize = 512;

thread_local! {
    static PIECES: RefCell<HashMap<PieceKey, Option<Piece>>> = RefCell::new(HashMap::new());
    static FALLBACKS: RefCell<HashMap<FallbackKey, Option<Arc<SymbolMask>>>> =
        RefCell::new(HashMap::new());
}

pub(super) fn hundredths(value: f32) -> u32 {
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

pub(super) fn piece_of(
    mark: Mark,
    index: u8,
    point: f32,
    weight: SymbolWeight,
    scale: f32,
) -> Option<Piece> {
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

pub fn resolves(mark: Mark, point: f32, scale: f32) -> bool {
    piece_of(mark, WHOLE, point, SymbolWeight::Regular, scale).is_some()
}

pub fn resolves_in_layers(mark: Mark, point: f32, scale: f32) -> bool {
    (0..mark.layers.len() as u8)
        .all(|index| piece_of(mark, index, point, SymbolWeight::Regular, scale).is_some())
}
