use crate::edit::apply_op;
use crate::image::{encode_bmp, write_atomic};
use crate::rpc::{self, Params, RpcError, RpcResult};
use crate::{DocState, Engine, check_page};
use reader_core::compare::{self, Change, Data, Kind, Options as CompareOptions};
use reader_core::{Bitmap, CancelToken, Document, ErrorKind, RenderRequest, Size};
use reader_ops::edit::{
    Anchor, DrawItem, FontSpec, HeaderFooterSlot, HeaderFooterSpec, ImageStampSpec, Numbering, Op,
    PaintStyle, ShapeCmd, StampFont, StampSpec, StandardFont, number_labels,
};
use reader_ops::inspect::Inspector;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const MOST_DIFF_PIXELS: f32 = 40_000_000.0;

static COMPARE_SEQ: AtomicU64 = AtomicU64::new(1);

fn op_result(st: &DocState, changed: &[usize]) -> Value {
    let mut out = st.status();
    out["changed"] = json!(changed);
    out["annotId"] = Value::Null;
    out
}

fn target_pages(doc: &Document, p: &Params<'_>) -> Result<Vec<usize>, RpcError> {
    let count = doc.page_count();
    if count == 0 {
        return Err(RpcError::params("the document has no pages"));
    }
    match p.usize_list("pages")? {
        Some(mut pages) if !pages.is_empty() => {
            for &page in &pages {
                check_page(doc, page)?;
            }
            pages.sort_unstable();
            pages.dedup();
            Ok(pages)
        }
        _ => Ok((0..count).collect()),
    }
}

fn parse_directed_rect(p: &Params<'_>, key: &str) -> Result<[f64; 4], RpcError> {
    let v = p
        .get(key)
        .ok_or_else(|| RpcError::params(format!("`{key}` is required")))?;
    if let Some(o) = v.as_object() {
        if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
            o.get("x0").and_then(Value::as_f64),
            o.get("y0").and_then(Value::as_f64),
            o.get("x1").and_then(Value::as_f64),
            o.get("y1").and_then(Value::as_f64),
        ) {
            if [x0, y0, x1, y1].iter().all(|n| n.is_finite()) {
                return Ok([x0, y0, x1, y1]);
            }
            return Err(RpcError::params(format!(
                "`{key}` coordinates must be finite numbers"
            )));
        }
        if let (Some(x), Some(y), Some(w), Some(h)) = (
            o.get("x").and_then(Value::as_f64),
            o.get("y").and_then(Value::as_f64),
            o.get("w")
                .or_else(|| o.get("width"))
                .and_then(Value::as_f64),
            o.get("h")
                .or_else(|| o.get("height"))
                .and_then(Value::as_f64),
        ) {
            if [x, y, w, h].iter().all(|n| n.is_finite()) {
                return Ok([x, y, x + w, y + h]);
            }
            return Err(RpcError::params(format!(
                "`{key}` coordinates must be finite numbers"
            )));
        }
    }
    if let Some(a) = v.as_array()
        && a.len() >= 4
        && let (Some(x), Some(y), Some(w), Some(h)) =
            (a[0].as_f64(), a[1].as_f64(), a[2].as_f64(), a[3].as_f64())
        && [x, y, w, h].iter().all(|n| n.is_finite())
    {
        return Ok([x, y, x + w, y + h]);
    }
    Err(RpcError::params(format!(
        "`{key}` must be {{ x0, y0, x1, y1 }}, {{ x, y, w, h }} or [x, y, w, h]"
    )))
}

fn normalize_rect(r: [f64; 4]) -> [f64; 4] {
    [
        r[0].min(r[2]),
        r[1].min(r[3]),
        r[0].max(r[2]),
        r[1].max(r[3]),
    ]
}

fn normalize_page_number_format(raw: &str) -> String {
    let trimmed = raw.trim();
    match trimmed {
        "" | "1" => "{n}".to_string(),
        "1 / N" | "1/N" => "{n} / {pages}".to_string(),
        "Page 1 of N" => "Page {n} of {pages}".to_string(),
        other => other.replace("{total}", "{pages}"),
    }
}

pub fn upright_rect(p: &Params<'_>, key: &str) -> Result<[f64; 4], RpcError> {
    let rect = normalize_rect(parse_directed_rect(p, key)?);
    if !(rect[2] > rect[0] && rect[3] > rect[1]) {
        return Err(RpcError::params(format!(
            "`{key}` must have positive width and height"
        )));
    }
    Ok(rect)
}

fn stamp_spec(
    font_size: f64,
    color: [f64; 3],
    opacity: f64,
    rotate: f64,
    anchor: Anchor,
    margin: f64,
    under: bool,
    artifact_subtype: Option<String>,
) -> StampSpec {
    StampSpec {
        font: StampFont::Helvetica,
        size: font_size,
        color,
        opacity,
        rotate,
        anchor,
        margin,
        offset: (0.0, 0.0),
        under,
        face: Some(FontSpec::Standard(StandardFont::Helvetica)),
        origin: None,
        invisible: false,
        letter_spacing: 0.0,
        ocg: None,
        artifact_subtype,
    }
}

pub fn add_page_numbers(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let pos_raw = p.opt_str("position").unwrap_or("bottom-center");
    let anchor = Anchor::parse(pos_raw).ok_or_else(|| {
        RpcError::params(format!(
            "unknown position `{pos_raw}` (top-left, top-center, top-right, bottom-left, bottom-center or bottom-right)"
        ))
    })?;
    let format = normalize_page_number_format(p.opt_str("format").unwrap_or("{n}"));
    let start = p
        .get("startNumber")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1);
    let font_size = p.opt_f64("fontSize").unwrap_or(10.5).clamp(4.0, 144.0);
    let margin = p.opt_f64("marginPt").unwrap_or(28.0).clamp(4.0, 288.0);
    let color = p.color("color").unwrap_or([0.22, 0.22, 0.26]);
    let artifact = match anchor {
        Anchor::TopLeft | Anchor::Top | Anchor::TopRight => "Header",
        _ => "Footer",
    };

    let mut st = shared.lock().unwrap();
    let pages = target_pages(&st.view, p)?;
    let count = st.view.page_count();
    let numbering = Numbering {
        format,
        start,
        bates: None,
    };
    let items = number_labels(&numbering, &pages, count);
    let spec = stamp_spec(
        font_size,
        color,
        1.0,
        0.0,
        anchor,
        margin,
        false,
        Some(artifact.to_string()),
    );
    apply_op(engine, &mut st, Op::Stamp { items, spec }, pages.clone())?;
    Ok(op_result(&st, &pages))
}

pub fn add_watermark(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let text = p
        .opt_str("text")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let image_path = p
        .opt_str("imagePath")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if text.is_none() && image_path.is_none() {
        return Err(RpcError::params(
            "a watermark requires either `text` or `imagePath`",
        ));
    }
    let image = match &image_path {
        Some(path) => Some(crate::pictures::load(Path::new(path))?),
        None => None,
    };
    let opacity = p.opt_f64("opacity").unwrap_or(0.25).clamp(0.05, 1.0);
    let rotation = p.opt_f64("rotation").unwrap_or(-45.0).clamp(-360.0, 360.0);
    let font_size = p.opt_f64("fontSize").unwrap_or(54.0).clamp(6.0, 400.0);
    let color = p.color("color").unwrap_or([0.45, 0.45, 0.5]);
    let pos_raw = p.opt_str("position").unwrap_or("center");
    let tiled = pos_raw.eq_ignore_ascii_case("tile");
    let anchor = if tiled {
        Anchor::Center
    } else {
        Anchor::parse(pos_raw).ok_or_else(|| {
            RpcError::params(format!(
                "unknown position `{pos_raw}` (center, tile, top-left, top-right, bottom-left or bottom-right)"
            ))
        })?
    };
    let behind = p.get("behind").and_then(Value::as_bool).unwrap_or(false);

    let mut st = shared.lock().unwrap();
    let pages = target_pages(&st.view, p)?;
    let op = if let Some(image) = image {
        let scale = if tiled {
            0.75
        } else if anchor == Anchor::Center {
            0.48
        } else {
            0.28
        };
        let spec = ImageStampSpec {
            scale,
            opacity,
            rotate: rotation,
            anchor,
            margin: 36.0,
            offset: (0.0, 0.0),
            origin: None,
            under: behind,
            ocg: None,
            artifact_subtype: Some("Watermark".to_string()),
        };
        Op::StampImage {
            pages: pages.clone(),
            image,
            spec,
        }
    } else {
        let label = text.unwrap_or_default();
        if tiled {
            let tile_size = (font_size * 0.62).clamp(10.0, 144.0);
            let spec = stamp_spec(
                tile_size,
                color,
                opacity,
                rotation,
                Anchor::Center,
                72.0,
                behind,
                Some("Watermark".to_string()),
            );
            let slots = [
                Anchor::TopLeft,
                Anchor::TopRight,
                Anchor::Center,
                Anchor::BottomLeft,
                Anchor::BottomRight,
            ]
            .into_iter()
            .map(|slot_anchor| HeaderFooterSlot {
                anchor: slot_anchor,
                text: label.clone(),
            })
            .collect();
            Op::HeaderFooter {
                spec: HeaderFooterSpec {
                    slots,
                    spec,
                    date: String::new(),
                    file: String::new(),
                    title: String::new(),
                    skip_first: false,
                    pages: Some(pages.clone()),
                },
            }
        } else {
            let items: Vec<(usize, String)> =
                pages.iter().map(|&page| (page, label.clone())).collect();
            let spec = stamp_spec(
                font_size,
                color,
                opacity,
                rotation,
                anchor,
                36.0,
                behind,
                Some("Watermark".to_string()),
            );
            Op::Stamp { items, spec }
        }
    };
    apply_op(engine, &mut st, op, pages.clone())?;
    Ok(op_result(&st, &pages))
}

fn clamped_crop_box(
    pw: f64,
    ph: f64,
    top: f64,
    right: f64,
    bottom: f64,
    left: f64,
    percent: bool,
) -> [f64; 4] {
    let (mut l, mut r, mut t, mut b) = if percent {
        (
            pw * (left / 100.0),
            pw * (right / 100.0),
            ph * (top / 100.0),
            ph * (bottom / 100.0),
        )
    } else {
        (left, right, top, bottom)
    };
    let min_w = 36.0_f64.min(pw).max(1.0);
    let min_h = 36.0_f64.min(ph).max(1.0);
    let max_x = (pw - min_w).max(0.0);
    if l + r > max_x && (l + r) > 0.0 {
        let k = max_x / (l + r);
        l *= k;
        r *= k;
    }
    let max_y = (ph - min_h).max(0.0);
    if t + b > max_y && (t + b) > 0.0 {
        let k = max_y / (t + b);
        t *= k;
        b *= k;
    }
    [l, t, pw - r, ph - b]
}

pub fn crop_pages(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let top = p.opt_f64("top").unwrap_or(0.0);
    let right = p.opt_f64("right").unwrap_or(0.0);
    let bottom = p.opt_f64("bottom").unwrap_or(0.0);
    let left = p.opt_f64("left").unwrap_or(0.0);
    if ![top, right, bottom, left]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.0)
    {
        return Err(RpcError::params(
            "crop margins (`top`, `right`, `bottom`, `left`) must be finite non-negative numbers",
        ));
    }
    let percent = match p.opt_str("unit").unwrap_or("pt") {
        "pt" => false,
        "percent" => true,
        other => {
            return Err(RpcError::params(format!(
                "unknown unit `{other}` (pt or percent)"
            )));
        }
    };

    let mut st = shared.lock().unwrap();
    let pages = target_pages(&st.view, p)?;
    let mut boxes = Vec::with_capacity(pages.len());
    for &page in &pages {
        let size = st.view.page_size(page)?;
        let rect = clamped_crop_box(
            f64::from(size.w),
            f64::from(size.h),
            top,
            right,
            bottom,
            left,
            percent,
        );
        boxes.push((page, rect));
    }
    apply_op(engine, &mut st, Op::Crop { boxes }, pages.clone())?;
    Ok(op_result(&st, &pages))
}

fn draw_item(shape: ShapeCmd, style: PaintStyle) -> DrawItem {
    DrawItem {
        shape,
        style,
        rotate_deg: 0.0,
        clip_rect: None,
        under: false,
        ocg: None,
    }
}

pub fn add_shape(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let page = p.usize("page")?;
    let kind = p.str("kind")?;
    let directed = parse_directed_rect(p, "rect")?;
    let norm = normalize_rect(directed);
    let opacity = p.opt_f64("opacity").unwrap_or(1.0).clamp(0.05, 1.0);
    let stroke_width = p.opt_f64("strokeWidth").unwrap_or(2.0).clamp(0.25, 72.0);
    let fill_color = p.color("fillColor");
    let stroke_color = p.color("strokeColor");

    let items = match kind {
        "rect" => {
            if !(norm[2] > norm[0] && norm[3] > norm[1]) {
                return Err(RpcError::params(
                    "`rect` must have positive width and height",
                ));
            }
            let stroke =
                stroke_color.or_else(|| fill_color.is_none().then_some([0.15, 0.39, 0.92]));
            let style = PaintStyle {
                fill: fill_color,
                stroke,
                stroke_width,
                fill_opacity: opacity,
                stroke_opacity: opacity,
                ..PaintStyle::default()
            };
            vec![draw_item(
                ShapeCmd::Rect {
                    rect: norm,
                    radius: 0.0,
                },
                style,
            )]
        }
        "ellipse" | "circle" => {
            if !(norm[2] > norm[0] && norm[3] > norm[1]) {
                return Err(RpcError::params(
                    "`rect` must have positive width and height",
                ));
            }
            let stroke =
                stroke_color.or_else(|| fill_color.is_none().then_some([0.15, 0.39, 0.92]));
            let style = PaintStyle {
                fill: fill_color,
                stroke,
                stroke_width,
                fill_opacity: opacity,
                stroke_opacity: opacity,
                ..PaintStyle::default()
            };
            vec![draw_item(ShapeCmd::Ellipse { rect: norm }, style)]
        }
        "line" => {
            let stroke = stroke_color.or(fill_color).unwrap_or([0.15, 0.39, 0.92]);
            let style = PaintStyle {
                fill: None,
                stroke: Some(stroke),
                stroke_width,
                line_cap: 1,
                line_join: 1,
                fill_opacity: opacity,
                stroke_opacity: opacity,
                ..PaintStyle::default()
            };
            vec![draw_item(
                ShapeCmd::Line {
                    from: [directed[0], directed[1]],
                    to: [directed[2], directed[3]],
                },
                style,
            )]
        }
        "arrow" => {
            let from = [directed[0], directed[1]];
            let to = [directed[2], directed[3]];
            let dx = to[0] - from[0];
            let dy = to[1] - from[1];
            let len = dx.hypot(dy);
            if len < 1.0 {
                return Err(RpcError::params("arrow endpoints must be distinct"));
            }
            let stroke = stroke_color.or(fill_color).unwrap_or([0.15, 0.39, 0.92]);
            let style = PaintStyle {
                fill: None,
                stroke: Some(stroke),
                stroke_width,
                line_cap: 1,
                line_join: 1,
                fill_opacity: opacity,
                stroke_opacity: opacity,
                ..PaintStyle::default()
            };
            let ux = dx / len;
            let uy = dy / len;
            let head = (stroke_width * 4.5).clamp(8.0, (len * 0.45).max(8.0));
            let wing = head * 0.55;
            let left_wing = [to[0] - ux * head - uy * wing, to[1] - uy * head + ux * wing];
            let right_wing = [to[0] - ux * head + uy * wing, to[1] - uy * head - ux * wing];
            vec![
                draw_item(ShapeCmd::Line { from, to }, style.clone()),
                draw_item(
                    ShapeCmd::PolyLine {
                        points: vec![left_wing, to, right_wing],
                    },
                    style,
                ),
            ]
        }
        other => {
            return Err(RpcError::params(format!(
                "unknown shape kind `{other}` (rect, ellipse, line or arrow)"
            )));
        }
    };

    let mut st = shared.lock().unwrap();
    check_page(&st.view, page)?;
    apply_op(engine, &mut st, Op::Draw { page, items }, vec![page])?;
    Ok(op_result(&st, &[page]))
}

fn open_other_error(e: reader_core::Error, password: Option<&str>) -> RpcError {
    if e.kind == ErrorKind::Encrypted {
        return match password {
            Some(pw) if !pw.is_empty() => RpcError::new(rpc::INVALID_PASSWORD, "INVALID_PASSWORD"),
            _ => RpcError::new(rpc::PASSWORD_REQUIRED, "PASSWORD_REQUIRED"),
        };
    }
    RpcError::from(e)
}

fn render_page_bitmap(
    doc: &Document,
    page: usize,
    scale: f32,
    cancel: &CancelToken,
) -> Result<Bitmap, RpcError> {
    let size = doc.page_size(page)?;
    let fit = RenderRequest::fitting_scale(size, scale);
    Ok(doc.render_complete(&RenderRequest::page(page, fit), cancel)?)
}

fn fields_and_notes(doc: &Document) -> Data {
    Inspector::from_document(doc).map_or_else(Data::default, |found| found.compare_data(true))
}

fn shared_scale(a: Option<Size>, b: Option<Size>, scale: f32) -> f32 {
    let most = |side: fn(&Size) -> f32| a.iter().chain(&b).map(side).fold(1.0f32, f32::max);
    let area = most(|size| size.w) * most(|size| size.h);
    scale.min((MOST_DIFF_PIXELS / area).sqrt())
}

fn sample_rgba(bmp: Option<&Bitmap>, x: u32, y: u32) -> [u8; 4] {
    let Some(b) = bmp else {
        return [255, 255, 255, 255];
    };
    if x >= b.width || y >= b.height {
        return [255, 255, 255, 255];
    }
    let off = ((y * b.width + x) * 4) as usize;
    [
        b.data[off],
        b.data[off + 1],
        b.data[off + 2],
        b.data[off + 3],
    ]
}

fn build_visual_diff(a: Option<&Bitmap>, b: Option<&Bitmap>) -> (u32, u32, Vec<u8>, f64) {
    let w = a.map_or(0, |x| x.width).max(b.map_or(0, |x| x.width));
    let h = a.map_or(0, |x| x.height).max(b.map_or(0, |x| x.height));
    if w == 0 || h == 0 {
        return (0, 0, Vec::new(), 0.0);
    }
    let total = u64::from(w) * u64::from(h);
    let mut rgba = vec![255u8; (total * 4) as usize];
    let mut diff_pixels = 0u64;
    for y in 0..h {
        for x in 0..w {
            let pa = sample_rgba(a, x, y);
            let pb = sample_rgba(b, x, y);
            let delta = pa[0]
                .abs_diff(pb[0])
                .max(pa[1].abs_diff(pb[1]))
                .max(pa[2].abs_diff(pb[2]));
            let off = ((y * w + x) * 4) as usize;
            if delta > 16 {
                diff_pixels += 1;
                let la = u32::from(pa[0]) * 3 + u32::from(pa[1]) * 6 + u32::from(pa[2]);
                let lb = u32::from(pb[0]) * 3 + u32::from(pb[1]) * 6 + u32::from(pb[2]);
                let tint = if la < lb {
                    [232u8, 68, 76]
                } else if lb < la {
                    [34u8, 178, 96]
                } else {
                    [238u8, 158, 28]
                };
                rgba[off] = ((u16::from(tint[0]) * 3 + u16::from(pb[0])) / 4) as u8;
                rgba[off + 1] = ((u16::from(tint[1]) * 3 + u16::from(pb[1])) / 4) as u8;
                rgba[off + 2] = ((u16::from(tint[2]) * 3 + u16::from(pb[2])) / 4) as u8;
                rgba[off + 3] = 255;
            } else {
                rgba[off] = ((u16::from(pb[0]) * 3 + 510) / 5) as u8;
                rgba[off + 1] = ((u16::from(pb[1]) * 3 + 510) / 5) as u8;
                rgba[off + 2] = ((u16::from(pb[2]) * 3 + 510) / 5) as u8;
                rgba[off + 3] = 255;
            }
        }
    }
    let ratio = (diff_pixels as f64 / total as f64 * 10000.0).round() / 10000.0;
    (w, h, rgba, ratio)
}

fn write_bmp_cache(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<String, RpcError> {
    let bmp = encode_bmp(width, height, rgba);
    write_atomic(path, &bmp)?;
    Ok(path.to_string_lossy().into_owned())
}

fn change_matches_pair(c: &Change, page_a: Option<usize>, page_b: Option<usize>) -> bool {
    if let (Some(pa), Some(side_a)) = (page_a, &c.a)
        && side_a.spans.iter().any(|sp| sp.page == pa)
    {
        return true;
    }
    if let (Some(pb), Some(side_b)) = (page_b, &c.b)
        && side_b.spans.iter().any(|sp| sp.page == pb)
    {
        return true;
    }
    c.a.is_none() && c.b.is_none() && page_b == Some(c.page)
}

pub fn compare_pdfs(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let (doc_id, doc_a, revision) = engine.view(p)?;
    let other_raw = PathBuf::from(p.str("otherPath")?);
    let other_path = std::fs::canonicalize(&other_raw).map_err(|e| {
        RpcError::io(std::io::Error::new(
            e.kind(),
            format!("{}: {e}", other_raw.display()),
        ))
    })?;
    let other_password = p.opt_str("otherPassword");
    let doc_b = Document::open_with_password(&other_path, other_password)
        .map_err(|e| open_other_error(e, other_password))?;
    let other_name = other_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("comparison.pdf")
        .to_string();
    let dpi = p.opt_f64("dpi").unwrap_or(108.0).clamp(36.0, 216.0) as f32;
    let scale = dpi / 72.0;

    let cancel = CancelToken::new();
    let opts = CompareOptions {
        graphics: true,
        forms: true,
        annotations: true,
        ..CompareOptions::default()
    };
    let diff = compare::compare(
        &doc_a,
        &doc_b,
        &fields_and_notes(&doc_a),
        &fields_and_notes(&doc_b),
        &opts,
        &cancel,
        |_| {},
    )?;

    let tag = COMPARE_SEQ.fetch_add(1, Ordering::Relaxed);
    let page_count_a = doc_a.page_count();
    let page_count_b = doc_b.page_count();
    let mut assigned = vec![false; diff.changes.len()];
    let mut changed_pages = Vec::new();
    let mut total_added = 0usize;
    let mut total_removed = 0usize;
    let mut pages_out = Vec::with_capacity(diff.alignment.pages.len());

    let pairs = &diff.alignment.pages;
    let any_diff_overall = !diff.summary.identical || page_count_a != page_count_b;

    for (idx, pair) in pairs.iter().enumerate() {
        let mut page_changes = Vec::new();
        let mut added_count = 0usize;
        let mut removed_count = 0usize;
        for (ci, c) in diff.changes.iter().enumerate() {
            if assigned[ci] {
                continue;
            }
            if change_matches_pair(c, pair.a, pair.b) {
                assigned[ci] = true;
                match c.kind {
                    Kind::Insert => added_count += 1,
                    Kind::Delete => removed_count += 1,
                    Kind::Change => {
                        added_count += 1;
                        removed_count += 1;
                    }
                    Kind::Move => {}
                }
                page_changes.push(json!({
                    "kind": c.kind.name(),
                    "subject": c.on.name(),
                    "textA": c.a.as_ref().map(|s| s.text.clone()),
                    "textB": c.b.as_ref().map(|s| s.text.clone()),
                    "label": c.label.clone(),
                }));
            }
        }
        let unmatched_side = pair.a.is_none() || pair.b.is_none();
        let has_diff = !page_changes.is_empty() || unmatched_side;
        if has_diff {
            changed_pages.push(idx);
        }
        total_added += added_count;
        total_removed += removed_count;

        let should_render = has_diff || (!any_diff_overall && idx == 0);
        let (image_a, image_b, image_diff, visual_diff_ratio) = if should_render {
            let scale = shared_scale(
                pair.a.and_then(|pa| doc_a.page_size(pa).ok()),
                pair.b.and_then(|pb| doc_b.page_size(pb).ok()),
                scale,
            );
            let bmp_a = pair
                .a
                .and_then(|pa| render_page_bitmap(&doc_a, pa, scale, &cancel).ok());
            let bmp_b = pair
                .b
                .and_then(|pb| render_page_bitmap(&doc_b, pb, scale, &cancel).ok());
            let prefix = format!("{doc_id}-cmp-r{revision}-{tag}-p{idx}");
            let path_a = match &bmp_a {
                Some(b) => Some(write_bmp_cache(
                    &engine.cache_dir.join(format!("{prefix}-a.bmp")),
                    b.width,
                    b.height,
                    &b.data,
                )?),
                None => None,
            };
            let path_b = match &bmp_b {
                Some(b) => Some(write_bmp_cache(
                    &engine.cache_dir.join(format!("{prefix}-b.bmp")),
                    b.width,
                    b.height,
                    &b.data,
                )?),
                None => None,
            };
            let (dw, dh, diff_rgba, ratio) = build_visual_diff(bmp_a.as_ref(), bmp_b.as_ref());
            let path_diff = if dw > 0 && dh > 0 {
                Some(write_bmp_cache(
                    &engine.cache_dir.join(format!("{prefix}-diff.bmp")),
                    dw,
                    dh,
                    &diff_rgba,
                )?)
            } else {
                None
            };
            (path_a, path_b, path_diff, ratio)
        } else {
            (None, None, None, 0.0)
        };

        pages_out.push(json!({
            "page": idx,
            "pageA": pair.a,
            "pageB": pair.b,
            "hasDiff": has_diff,
            "textChanges": page_changes,
            "addedCount": added_count,
            "removedCount": removed_count,
            "visualDiffRatio": visual_diff_ratio,
            "imageA": image_a,
            "imageB": image_b,
            "imageDiff": image_diff,
        }));
    }

    Ok(json!({
        "otherName": other_name,
        "pageCountA": page_count_a,
        "pageCountB": page_count_b,
        "changedPages": changed_pages,
        "summary": {
            "identical": diff.summary.identical && changed_pages.is_empty(),
            "inserts": diff.summary.inserts,
            "deletes": diff.summary.deletes,
            "changes": diff.summary.changes,
            "moves": diff.summary.moves,
            "text": diff.summary.text,
            "pages": diff.summary.pages,
            "graphics": diff.summary.graphics,
            "forms": diff.summary.forms,
            "annotations": diff.summary.annotations,
            "changedPageCount": changed_pages.len(),
            "addedCount": total_added,
            "removedCount": total_removed,
        },
        "pages": pages_out,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_of_opposite_shapes_share_a_picture_that_fits_in_memory() {
        let (wide, tall) = (Size::new(14_400.0, 100.0), Size::new(100.0, 14_400.0));
        let scale = shared_scale(Some(wide), Some(tall), 1.5);
        assert!((14_400.0 * scale).powi(2) <= MOST_DIFF_PIXELS * 1.01);
        let letter = Size::new(612.0, 792.0);
        assert_eq!(shared_scale(Some(letter), Some(letter), 3.0), 3.0);
        assert_eq!(shared_scale(None, None, 1.5), 1.5);
    }
}
