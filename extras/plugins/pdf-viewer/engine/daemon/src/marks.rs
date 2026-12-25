use crate::edit::edit_doc;
use crate::rpc::{self, Params, RpcError, RpcResult, round};
use crate::{DocState, Engine};
use reader_ops::edit::annots::{self, Markup, Shape};
use reader_ops::edit::{EditDoc, Op};
use serde_json::{Value, json};
use std::sync::Arc;

const MOST_POINTS: usize = 4096;

pub fn found(
    edit: &EditDoc,
    page: usize,
    index: usize,
) -> Result<(annots::PageAnnot, Option<Markup>), RpcError> {
    let missing = || RpcError::params(format!("page {page} has no annotation {index}"));
    let annot = annots::at(edit, page, index).ok_or_else(missing)?;
    let found = annots::list(edit, page)?
        .into_iter()
        .find(|a| a.annot == annot)
        .ok_or_else(missing)?;
    let markup = found.markup.clone();
    Ok((found, markup))
}

fn editable(
    edit: &EditDoc,
    page: usize,
    index: usize,
) -> Result<(annots::PageAnnot, Markup), RpcError> {
    let (found, markup) = found(edit, page, index)?;
    let markup =
        markup.ok_or_else(|| RpcError::new(rpc::UNSUPPORTED, "that annotation can't be edited"))?;
    Ok((found, markup))
}

pub fn dash(p: &Params<'_>) -> Vec<f64> {
    p.get("dash")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .take(8)
                .filter_map(Value::as_f64)
                .filter(|part| part.is_finite() && *part > 0.0)
                .collect()
        })
        .unwrap_or_default()
}

pub fn points(p: &Params<'_>) -> Result<Vec<[f64; 2]>, RpcError> {
    let raw = p
        .get("points")
        .and_then(Value::as_array)
        .ok_or_else(|| RpcError::params("`points` must be an array of points"))?;
    let points: Vec<[f64; 2]> = raw
        .iter()
        .take(MOST_POINTS)
        .filter_map(rpc::point)
        .filter(|q| q.iter().all(|n| n.is_finite()))
        .collect();
    if points.len() < 3 {
        return Err(RpcError::params("a polygon needs at least 3 points"));
    }
    Ok(points)
}

fn kind_of(shape: &Shape) -> &'static str {
    match shape {
        Shape::Highlight(_) => "highlight",
        Shape::Underline(_) => "underline",
        Shape::StrikeOut(_) => "strikeout",
        Shape::Squiggly(_) => "squiggly",
        Shape::Note(_) => "note",
        Shape::Ink(_) | Shape::PressureInk(_) => "ink",
        Shape::Square(_) => "rect",
        Shape::Circle(_) => "ellipse",
        Shape::Arrow(..) => "arrow",
        Shape::Line { .. } => "line",
        Shape::Polygon(_) => "polygon",
        Shape::PolyLine(_) => "polyline",
        Shape::Caret(_) => "caret",
        Shape::FreeText { .. } => "text",
    }
}

fn strokes_of(shape: &Shape) -> Vec<Vec<[f64; 2]>> {
    match shape {
        Shape::Ink(strokes) => strokes.clone(),
        Shape::PressureInk(strokes) => strokes
            .iter()
            .map(|stroke| stroke.iter().map(|q| [q[0], q[1]]).collect())
            .collect(),
        Shape::Polygon(points) | Shape::PolyLine(points) => vec![points.clone()],
        Shape::Arrow(from, to) | Shape::Line { from, to, .. } => vec![vec![*from, *to]],
        _ => Vec::new(),
    }
}

fn hex(color: [f64; 3]) -> String {
    let [r, g, b] = color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn glyphs(p: &Params<'_>) -> RpcResult {
    let text: String = p.str("text")?.chars().take(512).collect();
    let mut out = serde_json::Map::new();
    for glyph in annots::text_box_glyphs(&text)? {
        out.insert(
            glyph.character.to_string(),
            json!([
                round(glyph.width as f32),
                glyph
                    .outline
                    .iter()
                    .map(|at| at.map(|v| round(v as f32)))
                    .collect::<Vec<_>>()
                    .concat()
            ]),
        );
    }
    Ok(json!({ "glyphs": out }))
}

pub fn style(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let (page, index) = (p.usize("page")?, p.usize("index")?);
    let mut st = shared.lock().unwrap();
    crate::check_page(&st.view, page)?;
    let (_, markup) = editable(edit_doc(&mut st)?, page, index)?;
    let strokes: Vec<Vec<Value>> = strokes_of(&markup.shape)
        .into_iter()
        .map(|stroke| {
            stroke
                .into_iter()
                .map(|q| json!([round(q[0] as f32), round(q[1] as f32)]))
                .collect()
        })
        .collect();
    let font_size = match &markup.shape {
        Shape::FreeText { size, .. } => Some(*size),
        _ => None,
    };
    Ok(json!({
        "page": page,
        "index": index,
        "kind": kind_of(&markup.shape),
        "color": hex(markup.color),
        "fillColor": markup.fill_color.map(hex),
        "width": markup.width,
        "dash": markup.dash,
        "opacity": markup.opacity,
        "subject": markup.subject,
        "fontSize": font_size,
        "strokes": strokes,
    }))
}

fn change(page: usize, annot: reader_ops::pdf::Ref, markup: Markup) -> Op {
    let (_, date) = annots::stamp();
    Op::EditMarkup {
        page,
        annot,
        markup,
        date,
    }
}

pub fn restyle(
    st: &mut DocState,
    p: &Params<'_>,
    page: usize,
    index: usize,
) -> Result<Op, RpcError> {
    let (found, mut m) = editable(edit_doc(st)?, page, index)?;
    if let Some(color) = p.color("color") {
        m.color = color;
    }
    if p.0.get("fillColor").is_some() {
        m.fill_color = p.color("fillColor");
        if let Shape::FreeText { fill_color, .. } = &mut m.shape {
            *fill_color = m.fill_color;
        }
    }
    if let Some(width) = p.opt_f64("width") {
        m.width = width.clamp(0.1, 100.0);
    }
    if let Some(opacity) = p.opt_f64("opacity") {
        m.opacity = opacity.clamp(0.05, 1.0);
    }
    if p.get("dash").is_some() {
        m.dash = dash(p);
    }
    if let (Some(size), Shape::FreeText { size: set, .. }) = (p.opt_f64("fontSize"), &mut m.shape) {
        *set = size.clamp(2.0, 400.0);
    }
    if let Some(subject) = p.opt_str("subject") {
        m.subject = Some(subject.to_string());
    }
    if let Some(contents) = p.opt_str("contents") {
        m.contents = Some(contents.to_string());
    }
    if p.get("points").is_some() {
        m.shape = match m.shape {
            Shape::PolyLine(_) => Shape::PolyLine(points(p)?),
            _ => Shape::Polygon(points(p)?),
        };
    } else if p.get("rect").is_some() {
        let to = p.rect("rect")?;
        match &mut m.shape {
            Shape::FreeText { rect, .. } | Shape::Circle(rect) => *rect = to,
            shape => *shape = Shape::Square(to),
        }
    } else if p.get("start").is_some() {
        m.shape = m
            .shape
            .with_ends(p.point("start")?, p.point("end")?)
            .ok_or_else(|| RpcError::params("only a line or an arrow has ends"))?;
    }
    annots::hold_text(&mut m)?;
    Ok(change(page, found.annot, m))
}

pub fn fit(st: &mut DocState, page: usize, index: usize, rect: [f64; 4]) -> Result<Op, RpcError> {
    let (found, markup) = found(edit_doc(st)?, page, index)?;
    let (_, date) = annots::stamp();
    let whole = Op::SetAnnotRect {
        page,
        annot: found.annot,
        rect,
        date,
    };
    let Some(mut m) = markup else {
        return Ok(whole);
    };
    if let Shape::FreeText { rect: old, .. } = &mut m.shape {
        *old = rect;
        annots::hold_text(&mut m)?;
        return Ok(change(page, found.annot, m));
    }
    match m.shape.fitted(annots::bounds(&m), rect) {
        Some(shape) => {
            m.shape = shape;
            Ok(change(page, found.annot, m))
        }
        None => Ok(whole),
    }
}

pub fn resolve(
    st: &mut DocState,
    page: usize,
    index: usize,
    resolved: bool,
) -> Result<Op, RpcError> {
    let (found, _) = found(edit_doc(st)?, page, index)?;
    let (id, date) = annots::stamp();
    Ok(Op::AddMarkup {
        page,
        markup: Markup {
            shape: Shape::Note([found.rect[0], found.rect[1]]),
            contents: Some(if resolved { "Resolved" } else { "Reopened" }.to_string()),
            in_reply_to: Some(found.annot),
            state: Some(if resolved { "Completed" } else { "None" }.to_string()),
            flags: Some(30),
            ..Markup::default()
        },
        id,
        date,
    })
}

pub fn delete_many(st: &mut DocState, p: &Params<'_>, page: usize) -> Result<Op, RpcError> {
    let indexes = p.usize_list("indexes")?.unwrap_or_default();
    let edit = edit_doc(st)?;
    let items: Vec<_> = indexes
        .iter()
        .filter_map(|&index| annots::at(edit, page, index))
        .map(|annot| (page, annot))
        .collect();
    if items.is_empty() || items.len() != indexes.len() {
        return Err(RpcError::params(
            "`indexes` must name annotations of the page",
        ));
    }
    Ok(Op::DeleteAnnots { items })
}
