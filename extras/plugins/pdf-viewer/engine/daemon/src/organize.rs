use crate::edit::apply_op;
use crate::image::write_atomic;
use crate::rpc::{self, Params, RpcError, RpcResult};
use crate::{DocState, Engine};
use reader_ops::Bytes;
use reader_ops::edit::split_merge::{self, SplitMode};
use reader_ops::edit::{AssembleOptions, EditDoc, Op, OutlineMode, Pick, SaveMode, SaveOptions};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
struct OrganizeItemSpec {
    page: Option<usize>,
    rotate: i32,
    size: Option<[f64; 2]>,
}

fn ensure_edit(st: &mut DocState) -> Result<&mut EditDoc, RpcError> {
    if st.edit.is_none() {
        let pdf = st
            .base
            .engine_file()
            .ok_or_else(|| RpcError::new(rpc::UNSUPPORTED, "this document can't be edited"))?;
        let doc = reader_ops::edit::open_engine(pdf, st.password.as_deref(), Some(&st.path))?;
        st.edit = Some(doc);
    }
    Ok(st.edit.as_mut().expect("edit session"))
}

fn snapshot_edit(st: &DocState) -> Result<EditDoc, RpcError> {
    if let Some(edit) = &st.edit {
        return Ok(edit.clone());
    }
    let pdf = st
        .base
        .engine_file()
        .ok_or_else(|| RpcError::new(rpc::UNSUPPORTED, "this document can't be edited"))?;
    Ok(reader_ops::edit::open_engine(
        pdf,
        st.password.as_deref(),
        Some(&st.path),
    )?)
}

fn non_empty_path(p: &Params<'_>, keys: &[&str], name: &str) -> Result<PathBuf, RpcError> {
    let raw = p
        .first(keys)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| RpcError::params(format!("`{name}` must be a non-empty path")))?;
    Ok(PathBuf::from(raw))
}

fn ensure_parent_dir(path: &Path) -> Result<(), RpcError> {
    if let Some(parent) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

fn sanitize_prefix(raw: Option<&str>, fallback_path: &Path) -> String {
    let candidate = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            fallback_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "split".to_string());
    let stripped = candidate
        .strip_suffix(".pdf")
        .or_else(|| candidate.strip_suffix(".PDF"))
        .unwrap_or(&candidate);
    let cleaned: String = stripped
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '\0') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if trimmed.is_empty() {
        "split".to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_page_number(raw: &str, total: usize) -> Result<usize, RpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(RpcError::params(format!(
            "`{trimmed}` is not a valid page number"
        )));
    }
    let page: usize = trimmed
        .parse()
        .map_err(|_| RpcError::params(format!("`{trimmed}` is not a valid page number")))?;
    if page == 0 || page > total {
        return Err(RpcError::new(
            rpc::PAGE_OUT_OF_RANGE,
            format!("page {page} is out of range (1..={total})"),
        ));
    }
    Ok(page - 1)
}

pub fn parse_page_ranges(spec: &str, total: usize) -> Result<Vec<Vec<usize>>, RpcError> {
    if total == 0 {
        return Err(RpcError::params("document has no pages"));
    }
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(RpcError::params("`ranges` must not be empty"));
    }
    let mut groups = Vec::new();
    for segment in trimmed.split(',') {
        let part = segment.trim();
        if part.is_empty() {
            return Err(RpcError::params("empty page range segment"));
        }
        if let Some((left, right)) = part.split_once('-') {
            if right.contains('-') {
                return Err(RpcError::params(format!("invalid page range `{part}`")));
            }
            let start = parse_page_number(left, total)?;
            let end = parse_page_number(right, total)?;
            if start > end {
                return Err(RpcError::params(format!("reversed page range `{part}`")));
            }
            groups.push((start..=end).collect());
        } else {
            groups.push(vec![parse_page_number(part, total)?]);
        }
    }
    Ok(groups)
}

fn parse_organize_items(raw: &Value, page_count: usize) -> Result<Vec<OrganizeItemSpec>, RpcError> {
    let arr = raw
        .as_array()
        .ok_or_else(|| RpcError::params("`items` must be an array"))?;
    if arr.is_empty() {
        return Err(RpcError::params("`items` must not be empty"));
    }
    let mut specs = Vec::with_capacity(arr.len());
    for entry in arr {
        let obj = entry
            .as_object()
            .ok_or_else(|| RpcError::params("each item must be an object"))?;
        let page = match obj.get("page") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let idx = v.as_u64().map(|n| n as usize).ok_or_else(|| {
                    RpcError::params("`page` must be a non-negative integer or null")
                })?;
                if idx >= page_count {
                    return Err(RpcError::new(
                        rpc::PAGE_OUT_OF_RANGE,
                        format!("page {idx} is out of range (the document has {page_count} pages)"),
                    ));
                }
                Some(idx)
            }
        };
        let rotate = match obj.get("rotate") {
            None | Some(Value::Null) => 0,
            Some(v) => {
                let deg = v
                    .as_i64()
                    .ok_or_else(|| RpcError::params("`rotate` must be an integer"))?;
                if deg % 90 != 0 {
                    return Err(RpcError::params("`rotate` must be a multiple of 90"));
                }
                deg.rem_euclid(360) as i32
            }
        };
        let size = match (
            obj.get("width").and_then(Value::as_f64),
            obj.get("height").and_then(Value::as_f64),
        ) {
            (Some(w), Some(h)) if w.is_finite() && h.is_finite() => {
                Some([w.clamp(3.0, 14_400.0), h.clamp(3.0, 14_400.0)])
            }
            _ => None,
        };
        specs.push(OrganizeItemSpec { page, rotate, size });
    }
    Ok(specs)
}

pub fn merge_pdfs(_engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let raw_paths = p
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| RpcError::params("`paths` must be an array of at least 2 file paths"))?;
    if raw_paths.len() < 2 {
        return Err(RpcError::params(
            "`paths` must contain at least 2 file paths",
        ));
    }
    if raw_paths.len() > u16::MAX as usize {
        return Err(RpcError::params("too many input PDFs to merge"));
    }
    let mut paths = Vec::with_capacity(raw_paths.len());
    for entry in raw_paths {
        let s = entry
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RpcError::params("each entry in `paths` must be a non-empty string"))?;
        paths.push(PathBuf::from(s));
    }
    let dest = non_empty_path(p, &["destPath", "path"], "destPath")?;
    let outline = match p.opt_str("outlineMode").unwrap_or("keep") {
        "keep" => OutlineMode::Keep,
        "files" => {
            let names = paths
                .iter()
                .enumerate()
                .map(|(i, path)| {
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("Document {}", i + 1))
                })
                .collect();
            OutlineMode::Files(names)
        }
        "none" => OutlineMode::None,
        other => {
            return Err(RpcError::params(format!(
                "unknown outlineMode `{other}` (keep, files or none)"
            )));
        }
    };

    let first_bytes = Arc::new(Bytes::open(&paths[0])?);
    let mut doc = reader_ops::edit::open(first_bytes, None, Some(&paths[0]))?;
    let mut picks: Vec<Pick> = (0..doc.source(0).page_refs().len())
        .map(|page| Pick {
            source: 0,
            page,
            rotate: 0,
        })
        .collect();
    for path in &paths[1..] {
        let bytes = Arc::new(Bytes::open(path)?);
        let index = doc.source_count() as u16;
        let src = reader_ops::edit::source(bytes, None, Some(path), index)?;
        let count = src.page_refs().len();
        let si = doc.add_source(Arc::new(src));
        picks.extend((0..count).map(|page| Pick {
            source: si,
            page,
            rotate: 0,
        }));
    }
    if picks.is_empty() {
        return Err(RpcError::params("merged PDF has no pages"));
    }
    let page_count = picks.len();
    let options = AssembleOptions {
        outline,
        ..AssembleOptions::default()
    };
    doc.apply(Op::SetPages { picks, options })?;
    let (encrypt, _) = split_merge::merge_encryption(&doc)?;
    let bytes = doc.to_bytes(&SaveOptions {
        mode: SaveMode::Rewrite,
        encrypt,
        ..SaveOptions::default()
    })?;
    drop(doc);
    ensure_parent_dir(&dest)?;
    write_atomic(&dest, &bytes)?;
    Ok(json!({
        "path": dest.to_string_lossy(),
        "bytes": bytes.len(),
        "pageCount": page_count,
        "sources": paths.len(),
    }))
}

pub fn split_pdf(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let dest_dir = non_empty_path(p, &["destDir", "dir"], "destDir")?;
    let mode = p.str("mode")?;
    let (edit, doc_path) = {
        let st = shared.lock().unwrap();
        (snapshot_edit(&st)?, st.path.clone())
    };
    let page_count = edit.page_count();
    let parts: Vec<Vec<usize>> = match mode {
        "ranges" => parse_page_ranges(p.str("ranges")?, page_count)?,
        "every" => {
            let n = p.usize("every")?;
            if n == 0 {
                return Err(RpcError::params("`every` must be at least 1"));
            }
            if page_count == 0 {
                return Err(RpcError::params("document has no pages"));
            }
            split_merge::plan_split(page_count, &SplitMode::Every(n.min(page_count)), &[])?
                .into_iter()
                .map(|part| part.pages)
                .collect()
        }
        "all" => {
            if page_count == 0 {
                return Err(RpcError::params("document has no pages"));
            }
            split_merge::plan_split(page_count, &SplitMode::Every(1), &[])?
                .into_iter()
                .map(|part| part.pages)
                .collect()
        }
        other => {
            return Err(RpcError::params(format!(
                "unknown split mode `{other}` (ranges, every or all)"
            )));
        }
    };
    let prefix = sanitize_prefix(p.opt_str("prefix"), &doc_path);
    std::fs::create_dir_all(&dest_dir)?;
    let mut files = Vec::with_capacity(parts.len());
    for (idx, pages) in parts.into_iter().enumerate() {
        let bytes = split_merge::build_split_part_bytes(&edit, &pages)?;
        let out_path = dest_dir.join(format!("{prefix}-part-{}.pdf", idx + 1));
        write_atomic(&out_path, &bytes)?;
        files.push(json!({
            "path": out_path.to_string_lossy(),
            "pages": pages,
            "bytes": bytes.len(),
        }));
    }
    Ok(json!({
        "files": files,
        "count": files.len(),
    }))
}

pub fn extract_pages(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let dest = non_empty_path(p, &["destPath", "path"], "destPath")?;
    let pages = p
        .usize_list("pages")?
        .ok_or_else(|| RpcError::params("`pages` must be an array of integers"))?;
    if pages.is_empty() {
        return Err(RpcError::params("`pages` must not be empty"));
    }
    let edit = {
        let st = shared.lock().unwrap();
        snapshot_edit(&st)?
    };
    let page_count = edit.page_count();
    for &page in &pages {
        if page >= page_count {
            return Err(RpcError::new(
                rpc::PAGE_OUT_OF_RANGE,
                format!("page {page} is out of range (the document has {page_count} pages)"),
            ));
        }
    }
    let bytes = split_merge::build_split_part_bytes(&edit, &pages)?;
    drop(edit);
    ensure_parent_dir(&dest)?;
    write_atomic(&dest, &bytes)?;
    Ok(json!({
        "path": dest.to_string_lossy(),
        "bytes": bytes.len(),
        "pageCount": pages.len(),
    }))
}

pub fn blank_pick(edit: &mut EditDoc, [w, h]: [f64; 2]) -> Result<Pick, RpcError> {
    let index = u16::try_from(edit.source_count())
        .map_err(|_| RpcError::params("too many page sources"))?;
    let bytes = Arc::new(Bytes::Owned(reader_ops::edit::blank_pdf(w, h)));
    let source = reader_ops::edit::source(bytes, None, None, index)?;
    Ok(Pick {
        source: edit.add_source(Arc::new(source)),
        page: 0,
        rotate: 0,
    })
}

pub fn organize_pages(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let raw_items = p
        .get("items")
        .ok_or_else(|| RpcError::params("`items` must be a non-empty array"))?;
    let mut st = shared.lock().unwrap();
    let page_count = st.view.page_count();
    let specs = parse_organize_items(raw_items, page_count)?;
    let ref_page = specs.iter().find_map(|item| item.page).unwrap_or(0);
    let like = st.view.page_size(ref_page).ok();
    let default_size = [
        like.map_or(612.0, |s| f64::from(s.w)).clamp(3.0, 14_400.0),
        like.map_or(792.0, |s| f64::from(s.h)).clamp(3.0, 14_400.0),
    ];
    let edit = ensure_edit(&mut st)?;
    let current = edit.picks();
    for spec in &specs {
        if let Some(idx) = spec.page {
            if idx >= current.len() {
                return Err(RpcError::new(
                    rpc::PAGE_OUT_OF_RANGE,
                    format!(
                        "page {idx} is out of range (the document has {} pages)",
                        current.len()
                    ),
                ));
            }
        }
    }
    let mut blank_sources: HashMap<(u64, u64), usize> = HashMap::new();
    let mut picks = Vec::with_capacity(specs.len());
    for spec in &specs {
        match spec.page {
            Some(idx) => {
                let mut pick = current[idx];
                pick.rotate = (pick.rotate + spec.rotate).rem_euclid(360);
                picks.push(pick);
            }
            None => {
                let [w, h] = spec.size.unwrap_or(default_size);
                let key = ((w * 100.0).round() as u64, (h * 100.0).round() as u64);
                let blank_si = match blank_sources.get(&key) {
                    Some(&si) => si,
                    None => {
                        let si = blank_pick(edit, [w, h])?.source;
                        blank_sources.insert(key, si);
                        si
                    }
                };
                picks.push(Pick {
                    source: blank_si,
                    page: 0,
                    rotate: spec.rotate,
                });
            }
        }
    }
    let changed: Vec<usize> = (0..picks.len()).collect();
    apply_op(
        engine,
        &mut st,
        Op::SetPages {
            picks,
            options: AssembleOptions::default(),
        },
        changed.clone(),
    )?;
    let mut out = st.status();
    out["changed"] = json!(changed);
    out["annotId"] = Value::Null;
    Ok(out)
}

pub fn insert_pdf(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let path = non_empty_path(p, &["path", "sourcePath"], "path")?;
    let bytes = Arc::new(Bytes::open(&path)?);
    let mut st = shared.lock().unwrap();
    let edit = ensure_edit(&mut st)?;
    let mut picks = edit.picks();
    let at = p.opt_usize("at").unwrap_or(picks.len());
    if at > picks.len() {
        return Err(RpcError::new(
            rpc::PAGE_OUT_OF_RANGE,
            format!(
                "pages can't go in at {at} (the document has {} pages)",
                picks.len()
            ),
        ));
    }
    let mut next = edit.clone();
    let index = u16::try_from(next.source_count())
        .map_err(|_| RpcError::params("too many page sources"))?;
    let source = reader_ops::edit::source(bytes, p.opt_str("password"), Some(&path), index)?;
    let count = source.page_refs().len();
    if count == 0 {
        return Err(RpcError::params("that PDF has no pages"));
    }
    let source = next.add_source(Arc::new(source));
    picks.splice(
        at..at,
        (0..count).map(|page| Pick {
            source,
            page,
            rotate: 0,
        }),
    );
    let changed: Vec<usize> = (0..picks.len()).collect();
    *edit = next;
    apply_op(
        engine,
        &mut st,
        Op::SetPages {
            picks,
            options: AssembleOptions::default(),
        },
        changed.clone(),
    )?;
    let mut out = st.status();
    out["changed"] = json!(changed);
    out["annotId"] = Value::Null;
    out["insertedAt"] = json!(at);
    out["insertedCount"] = json!(count);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ranges_splits_valid_specs() {
        assert_eq!(
            parse_page_ranges("1-3, 4-6, 7", 7).unwrap(),
            vec![vec![0, 1, 2], vec![3, 4, 5], vec![6]]
        );
        assert_eq!(
            parse_page_ranges(" 2 - 4 , 1 , 2 - 2 ", 5).unwrap(),
            vec![vec![1, 2, 3], vec![0], vec![1]]
        );
    }

    #[test]
    fn parse_ranges_rejects_invalid_specs() {
        assert_eq!(
            parse_page_ranges("", 5).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
        assert_eq!(
            parse_page_ranges("   ", 5).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
        assert_eq!(
            parse_page_ranges("1", 0).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
        assert_eq!(
            parse_page_ranges("0-2", 5).unwrap_err().code,
            rpc::PAGE_OUT_OF_RANGE
        );
        assert_eq!(
            parse_page_ranges("1-6", 5).unwrap_err().code,
            rpc::PAGE_OUT_OF_RANGE
        );
        assert_eq!(
            parse_page_ranges("5-3", 5).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
        assert_eq!(
            parse_page_ranges("1-2-3", 5).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
        assert_eq!(
            parse_page_ranges("1,,2", 5).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
        assert_eq!(
            parse_page_ranges("1-", 5).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
        assert_eq!(
            parse_page_ranges("-2", 5).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
    }

    #[test]
    fn parse_organize_items_validates_pages_and_rotations() {
        let valid = json!([
            { "page": 1, "rotate": 90 },
            { "page": null },
            { "page": 0, "rotate": -90 }
        ]);
        let parsed = parse_organize_items(&valid, 2).unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].page, Some(1));
        assert_eq!(parsed[0].rotate, 90);
        assert_eq!(parsed[1].page, None);
        assert_eq!(parsed[1].rotate, 0);
        assert_eq!(parsed[2].page, Some(0));
        assert_eq!(parsed[2].rotate, 270);

        let oob = json!([{ "page": 2 }]);
        assert_eq!(
            parse_organize_items(&oob, 2).unwrap_err().code,
            rpc::PAGE_OUT_OF_RANGE
        );
        let bad_rot = json!([{ "page": 0, "rotate": 45 }]);
        assert_eq!(
            parse_organize_items(&bad_rot, 2).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
        let empty = json!([]);
        assert_eq!(
            parse_organize_items(&empty, 2).unwrap_err().code,
            rpc::INVALID_PARAMS
        );
    }

    #[test]
    fn sanitize_prefix_handles_paths_and_extensions() {
        assert_eq!(
            sanitize_prefix(Some("report.pdf"), Path::new("/tmp/a.pdf")),
            "report"
        );
        assert_eq!(
            sanitize_prefix(Some("../evil/name"), Path::new("/tmp/a.pdf")),
            "-evil-name"
        );
        assert_eq!(sanitize_prefix(None, Path::new("/tmp/deck.pdf")), "deck");
        assert_eq!(sanitize_prefix(Some("..."), Path::new("")), "split");
    }
}
