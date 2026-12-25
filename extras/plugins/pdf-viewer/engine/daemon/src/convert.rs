use crate::image::{write_atomic, write_staged};
use crate::rpc::{self, Params, RpcError, RpcResult};
use crate::{DocState, Engine, check_page};
use reader_core::{CancelToken, Document};
use reader_export::images::{
    PageImageFormat, bundle_zip, extract_embedded_images, render_page_image,
};
use reader_export::{Block, Format, Options, Report, TableMethod, plain};
use reader_ops::edit::pdfa;
use reader_ops::edit::{EditDoc, ImageInput, PageSize, SaveMode, SaveOptions};
use reader_ops::inspect::Inspector;
use reader_ops::pdf::durable::publish_new;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn dest_path(p: &Params<'_>) -> Result<(PathBuf, bool), RpcError> {
    let raw = p
        .first(&["destPath", "path"])
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| RpcError::params("`destPath` must be a non-empty string"))?;
    let trailing_sep = raw.ends_with('/') || raw.ends_with('\\');
    Ok((PathBuf::from(raw), trailing_sep))
}

fn pages_param(doc: &Document, p: &Params<'_>) -> Result<Vec<usize>, RpcError> {
    match p.usize_list("pages")? {
        Some(pages) if !pages.is_empty() => {
            for &page in &pages {
                check_page(doc, page)?;
            }
            Ok(pages)
        }
        _ => Ok((0..doc.page_count()).collect()),
    }
}

fn fixed_page(w: f64, h: f64, margin: f64, landscape: bool) -> PageSize {
    if landscape {
        PageSize::Fixed { w: h, h: w, margin }
    } else {
        PageSize::Fixed { w, h, margin }
    }
}

fn open_edit_doc(st: &DocState) -> Result<EditDoc, RpcError> {
    if let Some(edit) = &st.edit {
        return Ok(edit.clone());
    }
    let pdf = st
        .base
        .engine_file()
        .ok_or_else(|| RpcError::new(rpc::UNSUPPORTED, "this document can't be converted"))?;
    Ok(reader_ops::edit::open_engine(
        pdf,
        st.password.as_deref(),
        Some(&st.path),
    )?)
}

fn write_image_output(
    dest: &Path,
    is_dir: bool,
    entries: &[(String, Vec<u8>)],
) -> Result<usize, RpcError> {
    if entries.is_empty() {
        return Ok(0);
    }
    if is_dir {
        std::fs::create_dir_all(dest)?;
        let mut total = 0usize;
        for (name, bytes) in entries {
            write_atomic(&dest.join(name), bytes)?;
            total += bytes.len();
        }
        return Ok(total);
    }
    let wants_zip = dest
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
    if entries.len() == 1 && !wants_zip {
        write_atomic(dest, &entries[0].1)?;
        return Ok(entries[0].1.len());
    }
    let archive = bundle_zip(entries)?;
    write_atomic(dest, &archive)?;
    Ok(archive.len())
}

fn table_method_name(method: TableMethod) -> &'static str {
    match method {
        TableMethod::Lattice => "lattice",
        TableMethod::Hybrid => "hybrid",
        TableMethod::Stream => "stream",
    }
}

fn block_json(block: &Block) -> Value {
    match block {
        Block::Title(spans) => json!({ "kind": "title", "text": plain(spans) }),
        Block::Heading { level, text } => {
            json!({ "kind": "heading", "level": level, "text": plain(text) })
        }
        Block::Para(spans) => json!({ "kind": "paragraph", "text": plain(spans) }),
        Block::List { ordered, items } => json!({
            "kind": "list",
            "ordered": ordered,
            "items": items
                .iter()
                .map(|(depth, number, spans)| json!({
                    "depth": depth,
                    "number": number,
                    "text": plain(spans),
                }))
                .collect::<Vec<_>>(),
        }),
        Block::Code(lines) => json!({ "kind": "code", "lines": lines }),
        Block::Table {
            rows,
            header_rows,
            method,
            ..
        } => json!({
            "kind": "table",
            "rows": rows,
            "headerRows": header_rows,
            "method": table_method_name(*method),
        }),
        Block::Figure { path, alt } => json!({ "kind": "figure", "path": path, "alt": alt }),
        Block::Formula { number, text } => {
            json!({ "kind": "formula", "text": text, "number": number })
        }
        Block::Caption(spans) => json!({ "kind": "caption", "text": plain(spans) }),
        Block::Footnote {
            n,
            mark,
            text,
            referenced,
        } => json!({
            "kind": "footnote",
            "n": n,
            "mark": mark,
            "text": plain(text),
            "referenced": referenced,
        }),
        Block::Page {
            page,
            empty,
            reflows,
        } => json!({
            "kind": "page",
            "page": page + 1,
            "empty": empty,
            "reflows": reflows,
        }),
    }
}

fn report_json(report: &Report, words: usize) -> Value {
    let total_blocks = report.blocks.headings
        + report.blocks.paragraphs
        + report.blocks.lists
        + report.blocks.code
        + report.blocks.tables
        + report.blocks.figures
        + report.blocks.captions
        + report.blocks.footnotes
        + report.blocks.formulas;
    let tables: Vec<Value> = report
        .tables
        .iter()
        .map(|t| {
            json!({
                "page": t.page,
                "rows": t.rows,
                "columns": t.columns,
                "method": table_method_name(t.method),
            })
        })
        .collect();
    json!({
        "pages": report.pages,
        "pageCount": report.pages.len(),
        "words": words,
        "chars": report.chars,
        "tableCount": report.tables.len(),
        "tables": tables,
        "blockCount": total_blocks,
        "blocks": {
            "headings": report.blocks.headings,
            "paragraphs": report.blocks.paragraphs,
            "lists": report.blocks.lists,
            "listItems": report.blocks.list_items,
            "code": report.blocks.code,
            "tables": report.blocks.tables,
            "figures": report.blocks.figures,
            "captions": report.blocks.captions,
            "footnotes": report.blocks.footnotes,
        },
        "images": report.images,
        "headingSource": report.heading_source,
        "ocrPages": report.ocr_pages,
        "pagesWithoutText": report.pages_without_text,
        "unmappedPages": report.unmapped_pages,
        "furnitureLines": report.furniture_lines,
        "failedPages": report.failed_pages,
        "ms": report.ms,
    })
}

pub fn new_pdf(p: &Params<'_>) -> RpcResult {
    let (dest, _) = dest_path(p)?;
    let size = match p.opt_str("pageSize").unwrap_or("letter") {
        "letter" => [612.0, 792.0],
        "a4" => [595.28, 841.89],
        other => {
            return Err(RpcError::params(format!(
                "unknown pageSize `{other}` (letter or a4)"
            )));
        }
    };
    let taken = || RpcError::params("a file is already there");
    if dest.exists() {
        return Err(taken());
    }
    let bytes = reader_ops::edit::new_blank(1, size)?.to_bytes(&SaveOptions {
        mode: SaveMode::Rewrite,
        new_file: true,
        ..SaveOptions::default()
    })?;
    let staged = write_staged(&dest, &bytes)?;
    if let Err(e) = publish_new(&staged, &dest) {
        let _ = std::fs::remove_file(&staged);
        return Err(match e.kind() {
            std::io::ErrorKind::AlreadyExists => taken(),
            _ => e.into(),
        });
    }
    Ok(json!({ "path": dest.to_string_lossy(), "bytes": bytes.len(), "pageCount": 1 }))
}

pub fn images_to_pdf(_engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let (dest, _) = dest_path(p)?;
    let raw_paths = p
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| RpcError::params("`paths` must be an array of image file paths"))?;
    if raw_paths.is_empty() {
        return Err(RpcError::params("`paths` must not be empty"));
    }
    let mut inputs = Vec::with_capacity(raw_paths.len());
    for entry in raw_paths {
        let path_str = entry
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| RpcError::params("each entry in `paths` must be a file path string"))?;
        let path = Path::new(path_str);
        let image = crate::pictures::load(path)?;
        inputs.push(ImageInput {
            name: image.name,
            bytes: Arc::unwrap_or_clone(image.bytes),
        });
    }
    let landscape = p.bool("landscape");
    let margin = p.opt_f64("marginPt").unwrap_or(0.0).clamp(0.0, 288.0);
    let page_size = match p.opt_str("pageSize").unwrap_or("fit") {
        "fit" | "natural" => PageSize::Natural,
        "letter" => fixed_page(612.0, 792.0, margin, landscape),
        "a4" => fixed_page(595.28, 841.89, margin, landscape),
        other => {
            return Err(RpcError::params(format!(
                "unknown pageSize `{other}` (fit, letter or a4)"
            )));
        }
    };
    let doc = reader_ops::edit::images_to_pdf(&inputs, page_size)?;
    let bytes = doc.to_bytes(&SaveOptions {
        mode: SaveMode::Rewrite,
        new_file: true,
        ..SaveOptions::default()
    })?;
    write_atomic(&dest, &bytes)?;
    Ok(json!({
        "path": dest.to_string_lossy(),
        "bytes": bytes.len(),
        "pageCount": doc.page_count(),
    }))
}

pub fn pdf_to_images(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let (_, doc, _) = engine.view(p)?;
    let (dest, trailing_sep) = dest_path(p)?;
    let pages = pages_param(&doc, p)?;
    let (img_format, format_label) = match p.opt_str("format").unwrap_or("jpg") {
        "jpg" | "jpeg" => (PageImageFormat::Jpeg, "jpg"),
        "png" => (PageImageFormat::Png, "png"),
        "webp" => (PageImageFormat::Webp, "webp"),
        other => {
            return Err(RpcError::params(format!(
                "unknown image format `{other}` (jpg, png or webp)"
            )));
        }
    };
    let mode = p.opt_str("mode").unwrap_or("pages");
    let cancel = CancelToken::new();
    let entries = match mode {
        "pages" => {
            let dpi = p.opt_f64("dpi").unwrap_or(150.0).clamp(36.0, 600.0) as f32;
            let quality = p.opt_usize("quality").unwrap_or(90).clamp(1, 100) as u8;
            let mut out = Vec::with_capacity(pages.len());
            for &page in &pages {
                let (encoded, _, _) =
                    render_page_image(&doc, page, dpi, None, img_format, quality, &cancel)?;
                out.push((
                    format!("page-{:04}.{}", page + 1, img_format.extension()),
                    encoded,
                ));
            }
            out
        }
        "extract" => {
            let insp = Inspector::from_document(&doc).ok_or_else(|| {
                RpcError::new(rpc::UNSUPPORTED, "the document can't be inspected")
            })?;
            let decode_to_png = img_format == PageImageFormat::Png && p.opt_str("format").is_some();
            let skip_small = p.bool("skipSmall");
            extract_embedded_images(&insp, &pages, decode_to_png, skip_small, &cancel)?
        }
        other => {
            return Err(RpcError::params(format!(
                "unknown mode `{other}` (pages or extract)"
            )));
        }
    };
    let is_dir = trailing_sep || dest.is_dir();
    let bytes = write_image_output(&dest, is_dir, &entries)?;
    Ok(json!({
        "path": dest.to_string_lossy(),
        "bytes": bytes,
        "count": entries.len(),
        "format": format_label,
    }))
}

pub fn convert_pdfa(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let (dest, _) = dest_path(p)?;
    let level = match p
        .opt_str("level")
        .unwrap_or("2b")
        .to_ascii_lowercase()
        .as_str()
    {
        "2b" | "a2b" | "pdf/a-2b" | "pdfa-2b" => "2b",
        other => {
            return Err(RpcError::new(
                rpc::UNSUPPORTED,
                format!("PDF/A level `{other}` is not supported (Darkline supports `2b`)"),
            ));
        }
    };
    let shared = engine.doc(p)?;
    let edit = {
        let st = shared.lock().unwrap();
        open_edit_doc(&st)?
    };
    let (bytes, warnings) = pdfa::save_pdfa_2b_bytes(&edit)?;
    let conformant = !warnings.iter().any(|w| w.ends_with("is not embedded"));
    write_atomic(&dest, &bytes)?;
    Ok(json!({
        "path": dest.to_string_lossy(),
        "bytes": bytes.len(),
        "level": level,
        "conformant": conformant,
        "warnings": warnings,
    }))
}

pub fn export_document(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let (_, doc, _) = engine.view(p)?;
    let (dest, _) = dest_path(p)?;
    let pages = pages_param(&doc, p)?;
    let cancel = CancelToken::new();
    let raw_format = p.str("format")?;
    let (bytes, canonical, report) = match raw_format {
        "json" => {
            let opts = Options::default();
            let (blocks, mut report) = reader_export::convert(&doc, &pages, &opts, None, &cancel)?;
            let serialized: Vec<Value> = blocks.iter().map(block_json).collect();
            let payload = json!({
                "pages": report.pages,
                "blocks": serialized,
            });
            let bytes = serde_json::to_vec_pretty(&payload)
                .map_err(|e| RpcError::new(rpc::ENGINE_ERROR, e.to_string()))?;
            report.chars = bytes.len();
            (bytes, "json", report)
        }
        other => {
            let (format, canonical) = match other {
                "docx" | "word" => (Format::Docx, "docx"),
                "xlsx" | "excel" => (Format::Xlsx, "xlsx"),
                "markdown" | "md" => (Format::Markdown, "markdown"),
                "text" | "txt" => (Format::Text, "text"),
                _ => {
                    return Err(RpcError::params(format!(
                        "unknown format `{other}` (docx, xlsx, markdown, text or json)"
                    )));
                }
            };
            let opts = Options {
                format,
                page_breaks: p.bool("pageBreaks"),
                page_markers: p.bool("pageMarkers"),
                front_matter: p.bool("frontMatter"),
                keep_furniture: p.bool("keepFurniture"),
                ..Options::default()
            };
            let mut buf = Vec::new();
            let report = reader_export::export(&doc, &pages, &opts, None, &cancel, &mut buf)?;
            (buf, canonical, report)
        }
    };
    let words: usize = pages
        .iter()
        .filter_map(|&page| doc.text_page(page).ok().map(|tp| tp.words.len()))
        .sum();
    write_atomic(&dest, &bytes)?;
    Ok(json!({
        "path": dest.to_string_lossy(),
        "bytes": bytes.len(),
        "format": canonical,
        "report": report_json(&report, words),
    }))
}
