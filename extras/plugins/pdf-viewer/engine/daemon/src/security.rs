use crate::edit::apply_op;
use crate::export::unchanged;
use crate::rpc::{self, Params, RpcError, RpcResult};
use crate::{DocState, Engine, check_page};
use reader_core::{CancelToken, ErrorKind, OcrParams};
use reader_ops::Bytes;
use reader_ops::edit::compress::{self, Level, Reduced};
use reader_ops::edit::repair::{self, Damage};
use reader_ops::edit::scan::LayerWord;
use reader_ops::edit::{EditDoc, EncryptOptions, Op, SaveMode, SaveOptions};
use reader_ops::pdf::crypt;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const LEAST_TARGET: u64 = 1024;
const MOST_ESTIMATED: u64 = 512 * 1024 * 1024;

fn dest_path(p: &Params<'_>) -> Result<PathBuf, RpcError> {
    let raw = p
        .first(&["destPath", "path"])
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| RpcError::params("`destPath` must be a string"))?;
    let path = PathBuf::from(raw);
    Ok(
        match (
            path.parent()
                .filter(|d| !d.as_os_str().is_empty())
                .map(std::fs::canonicalize),
            path.file_name(),
        ) {
            (Some(Ok(dir)), Some(name)) => dir.join(name),
            _ => path,
        },
    )
}

fn free_dest(engine: &Engine, p: &Params<'_>) -> Result<PathBuf, RpcError> {
    let dest = dest_path(p)?;
    let same = std::fs::canonicalize(&dest).unwrap_or_else(|_| dest.clone());
    let open: Vec<_> = engine.docs.lock().unwrap().values().cloned().collect();
    let is_dest = |path: &PathBuf| {
        *path == dest || std::fs::canonicalize(path).is_ok_and(|open| open == same)
    };
    if open.iter().any(|doc| is_dest(&doc.lock().unwrap().path)) {
        return Err(RpcError::params(
            "that PDF is open; choose another name for the copy",
        ));
    }
    Ok(dest)
}

fn canonical_existing(raw: &str) -> Result<PathBuf, RpcError> {
    let path = PathBuf::from(raw);
    std::fs::canonicalize(&path).map_err(|e| {
        RpcError::io(std::io::Error::new(
            e.kind(),
            format!("{}: {e}", path.display()),
        ))
    })
}

fn opt_bool(p: &Params<'_>, key: &str, default: bool) -> bool {
    p.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn open_file_error(e: reader_core::Error, password: Option<&str>) -> RpcError {
    if e.kind == ErrorKind::Encrypted {
        return match password {
            Some(pw) if !pw.is_empty() => RpcError::new(rpc::INVALID_PASSWORD, "INVALID_PASSWORD"),
            _ => RpcError::new(rpc::PASSWORD_REQUIRED, "PASSWORD_REQUIRED"),
        };
    }
    RpcError::from(e)
}

fn clone_edit_doc(st: &DocState) -> Result<EditDoc, RpcError> {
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

fn open_doc_from_params(
    engine: &Arc<Engine>,
    p: &Params<'_>,
) -> Result<(EditDoc, PathBuf), RpcError> {
    if let Some(raw) = p.opt_str("sourcePath").filter(|s| !s.trim().is_empty()) {
        let src = canonical_existing(raw)?;
        let password = p.opt_str("password").filter(|s| !s.is_empty());
        let bytes = Arc::new(Bytes::open(&src)?);
        let doc = reader_ops::edit::open(bytes, password, Some(&src))
            .map_err(|e| open_file_error(e, password))?;
        return Ok((doc, src));
    }
    if p.opt_str("docId").is_some() {
        let shared = engine.doc(p)?;
        let st = shared.lock().unwrap();
        let doc = clone_edit_doc(&st)?;
        return Ok((doc, st.path.clone()));
    }
    Err(RpcError::params("`sourcePath` or `docId` is required"))
}

fn compression_level(raw: Option<&str>) -> Result<(&'static str, Level), RpcError> {
    match raw.unwrap_or("recommended") {
        "low" | "lossless" => Ok(("low", Level::Lossless)),
        "recommended" | "balanced" => Ok(("recommended", Level::Balanced)),
        "extreme" | "smallest" => Ok(("extreme", Level::Smallest)),
        other => Err(RpcError::params(format!(
            "unknown compression level `{other}` (low, recommended or extreme)"
        ))),
    }
}

fn saved_percent(before: u64, after: u64) -> f64 {
    if before == 0 {
        return 0.0;
    }
    let saved = before as f64 - after as f64;
    (saved * 1000.0 / before as f64).round() / 10.0
}

fn repair_summary(damage: &Damage) -> String {
    if !damage.damaged && damage.objects_lost == 0 {
        return "No structural damage detected; wrote a clean rewritten copy.".to_string();
    }
    let mut parts: Vec<String> = damage
        .repairs
        .iter()
        .map(|fix| fix.description.clone())
        .collect();
    if damage.objects_lost > 0 {
        parts.push(format!(
            "{} unreadable object reference(s) skipped",
            damage.objects_lost
        ));
    }
    if parts.is_empty() {
        "Rebuilt PDF structure and cross-reference table.".to_string()
    } else {
        parts.join("; ")
    }
}

fn target_bytes(p: &Params<'_>) -> Result<Option<u64>, RpcError> {
    match p.get("targetBytes") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .filter(|bytes| *bytes >= LEAST_TARGET)
            .map(Some)
            .ok_or_else(|| {
                RpcError::params(format!(
                    "`targetBytes` must be a whole number of at least {LEAST_TARGET}"
                ))
            }),
    }
}

fn copy_to_reduce(engine: &Engine, p: &Params<'_>) -> Result<(EditDoc, u64), RpcError> {
    let shared = engine.doc(p)?;
    let st = shared.lock().unwrap();
    let on_disk = std::fs::metadata(&st.path).map(|m| m.len()).unwrap_or(0);
    Ok((as_edited(clone_edit_doc(&st)?, &st)?, on_disk))
}

fn as_edited(doc: EditDoc, st: &DocState) -> Result<EditDoc, RpcError> {
    if !doc.has_overlay() {
        return Ok(doc);
    }
    let bytes = doc.to_bytes(&SaveOptions {
        new_file: true,
        encrypt: crypt::kept(doc.source(0))?,
        ..SaveOptions::default()
    })?;
    Ok(reader_ops::edit::open(
        Arc::new(Bytes::Owned(bytes)),
        st.password.as_deref(),
        Some(&st.path),
    )?)
}

fn reduced_json(reduced: &Reduced, on_disk: u64) -> Value {
    let before = if reduced.before > 0 {
        reduced.before
    } else {
        on_disk
    };
    json!({
        "originalBytes": before,
        "compressedBytes": reduced.after,
        "savedBytes": (i128::from(before) - i128::from(reduced.after)) as i64,
        "savedPercent": saved_percent(before, reduced.after),
        "imagesRecompressed": reduced.images,
    })
}

fn reduce_failed(e: compress::Failed) -> RpcError {
    RpcError::from(reader_core::Error::from(e))
}

pub fn compress_pdf(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let dest = free_dest(engine, p)?;
    let target = target_bytes(p)?;
    let (level_name, level) = compression_level(p.opt_str("level"))?;
    let (doc, on_disk) = copy_to_reduce(engine, p)?;
    let cancel = CancelToken::new();
    let mut out = match target {
        Some(bytes) => {
            let fitted =
                compress::reduce_to_target(&doc, bytes, &dest, &cancel).map_err(reduce_failed)?;
            let mut out = reduced_json(&fitted.reduced, on_disk);
            out["targetBytes"] = json!(bytes);
            out["met"] = json!(fitted.met);
            out["maxDpi"] = json!(fitted.rung.map(|(dpi, _)| dpi));
            out["quality"] = json!(fitted.rung.map(|(_, quality)| quality));
            out
        }
        None => {
            let reduced = compress::reduce(&doc, level, &dest, &cancel).map_err(reduce_failed)?;
            let mut out = reduced_json(&reduced, on_disk);
            out["level"] = json!(level_name);
            out
        }
    };
    out["path"] = json!(dest.to_string_lossy());
    Ok(out)
}

pub fn estimate_compression(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let (level_name, level) = compression_level(p.opt_str("level"))?;
    let source = engine.doc(p)?.lock().unwrap().path.clone();
    if std::fs::metadata(source).is_ok_and(|file| file.len() > MOST_ESTIMATED) {
        return Err(RpcError::new(
            rpc::UNSUPPORTED,
            "this PDF is too large to estimate",
        ));
    }
    let (doc, on_disk) = copy_to_reduce(engine, p)?;
    let (_, reduced) =
        compress::reduce_to_bytes(&doc, level, &CancelToken::new()).map_err(reduce_failed)?;
    let mut out = reduced_json(&reduced, on_disk);
    out["level"] = json!(level_name);
    Ok(out)
}

pub fn repair_pdf(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let dest = free_dest(engine, p)?;
    let (doc, source_path) = open_doc_from_params(engine, p)?;
    let in_place = dest == source_path;
    let damage = repair::check(&doc);
    let report = repair::write(&doc, &dest, in_place)?;
    let summary = repair_summary(&damage);
    Ok(json!({
        "path": dest.to_string_lossy(),
        "bytes": report.bytes,
        "pageCount": doc.page_count(),
        "damaged": damage.damaged,
        "summary": summary,
        "repairs": damage.repairs,
        "objectsRecovered": damage.objects_recovered,
        "objectsLost": damage.objects_lost,
        "pagesClaimed": damage.pages_claimed,
        "pagesFound": damage.pages_found,
    }))
}

pub fn ocr_document(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let id = p.str("docId")?;
    let (doc, revision) = {
        let st = shared.lock().unwrap();
        (st.view.clone(), st.revision)
    };
    let mut pages = match p.usize_list("pages")? {
        Some(list) if !list.is_empty() => {
            for &page in &list {
                check_page(&doc, page)?;
            }
            list
        }
        _ => (0..doc.page_count()).collect(),
    };
    pages.sort_unstable();
    pages.dedup();
    let dpi = p.opt_f64("dpi").unwrap_or(300.0).clamp(72.0, 600.0) as f32;
    let embed = opt_bool(p, "embed", true);
    let ocr = engine.ocr_engine()?;
    let mut recognized = Vec::with_capacity(pages.len());
    let mut failed_pages = Vec::new();
    let mut total_words = 0usize;
    let mut pages_processed = 0usize;
    for page in pages {
        match doc.recognize(
            page,
            ocr,
            OcrParams { force: true, dpi },
            &CancelToken::new(),
        ) {
            Ok(result) => {
                let words = LayerWord::from_ocr(&result);
                total_words += words.len();
                pages_processed += 1;
                recognized.push((page, result, words));
            }
            Err(_) => {
                failed_pages.push(page);
            }
        }
    }
    let mut changed = Vec::new();
    let mut st = if embed {
        unchanged(engine, id, &shared, revision)?
    } else {
        shared.lock().unwrap()
    };
    if embed {
        for (page, _, words) in recognized {
            if words.is_empty() {
                continue;
            }
            apply_op(
                engine,
                &mut st,
                Op::AddTextLayer { page, words },
                vec![page],
            )?;
            changed.push(page);
        }
    } else if st.view.id() == doc.id() {
        for (page, result, _) in recognized {
            let _ = st.view.set_ocr(page, (*result).clone());
        }
    }
    let embedded = embed && !changed.is_empty();
    Ok(json!({
        "status": st.status(),
        "pagesProcessed": pages_processed,
        "totalWords": total_words,
        "embedded": embedded,
        "changed": changed,
        "failedPages": failed_pages,
    }))
}

pub fn protect_pdf(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let dest = free_dest(engine, p)?;
    let user_password = p.opt_str("userPassword").unwrap_or("").to_string();
    let explicit_owner = p.opt_str("ownerPassword").unwrap_or("");
    if user_password.is_empty() && explicit_owner.is_empty() {
        return Err(RpcError::params(
            "at least one of `userPassword` or `ownerPassword` must be non-empty",
        ));
    }
    let owner_password = if !explicit_owner.is_empty() {
        explicit_owner.to_string()
    } else {
        let mut buf = [0u8; 16];
        crypt::random(&mut buf)?;
        buf.iter().map(|b| format!("{b:02x}")).collect()
    };
    let allow_print = opt_bool(p, "allowPrint", true);
    let allow_copy = opt_bool(p, "allowCopy", true);
    let allow_modify = opt_bool(p, "allowModify", true);
    let allow_annotate = opt_bool(p, "allowAnnotate", true);
    let (doc, source_path) = {
        let st = shared.lock().unwrap();
        (clone_edit_doc(&st)?, st.path.clone())
    };
    let in_place = dest == source_path;
    let encrypt = EncryptOptions {
        user_password,
        owner_password,
        print: allow_print,
        print_high_quality: allow_print,
        modify: allow_modify,
        copy: allow_copy,
        annotate: allow_annotate,
        fill_forms: allow_annotate || allow_modify,
        accessibility: true,
        assemble: allow_modify,
        encrypt_metadata: true,
    };
    let options = SaveOptions {
        mode: SaveMode::Rewrite,
        encrypt: Some(encrypt),
        new_file: !in_place,
        ..SaveOptions::default()
    };
    let report = doc.save(&dest, in_place, &options)?;
    Ok(json!({
        "path": dest.to_string_lossy(),
        "bytes": report.bytes,
        "encrypted": true,
    }))
}

pub fn unlock_pdf(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let dest = free_dest(engine, p)?;
    let (doc, source_path) = open_doc_from_params(engine, p)?;
    let in_place = dest == source_path;
    let options = SaveOptions {
        mode: SaveMode::Rewrite,
        encrypt: None,
        new_file: !in_place,
        ..SaveOptions::default()
    };
    let report = doc.save(&dest, in_place, &options)?;
    Ok(json!({
        "path": dest.to_string_lossy(),
        "bytes": report.bytes,
        "encrypted": false,
    }))
}
