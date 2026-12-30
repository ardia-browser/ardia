//! Read-only reports on a document's structure.
//!
//! [`Inspector`] opens the bytes with hayro's lazy parser (the one reader-core renders with), so
//! a report reads only the objects it needs: listing the fonts of a 1000-page book reads the
//! pages' resource dictionaries, not their content.

mod annots;
mod files;
mod forms;
mod images;
mod labels;
pub mod media;
mod models;
mod resources;

pub use annots::{Action, Annotation, Dest, Link, OutlineEntry, ViewName};
#[allow(unused_imports)]
pub use models::{error_code, Activation, ModelMeta, ModelReport, SceneStats, Units, ViewSummary};
pub use files::Attachment;
pub use media::{MAX_MEDIA, MediaClip, MediaItem, MediaReport, MoviePlay, PlayParams, SoundInfo};
pub use forms::{Field, Form, Widget};
pub use images::{ExtractMode, ImageInfo, ImagePlacement, PageImageHit, PageImages, PixelData, hit_in};
pub use labels::{NamedDestInfo, PageLabelInfo, PageLabelRangeInfo};
pub use resources::{FontInfo, Layer, LayerConfig, LayerOrderNode};

use crate::util::{Bytes, bad_pdf, decode_text, pdf_date};
use hayro_interpret::hayro_syntax::object::{Array, Dict, MaybeRef, Name, Object, ObjectIdentifier, String as PdfString};
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::hayro_syntax::{DecryptionError, LoadPdfError, Pdf, PdfData};
use hayro_interpret::util::TransformExt;
use kurbo::Affine;
use reader_core::{Error, ErrorKind, Point, Quad, Rect, Result};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// An open document, for structure reports.
pub struct Inspector {
    pdf: Arc<Pdf>,
    bytes: Arc<Bytes>,
    page_ids: HashMap<ObjectIdentifier, usize>,
    dests: OnceLock<HashMap<Vec<u8>, Dest>>,
    ocg_visibility: Option<Arc<hayro_interpret::OcgVisibility>>,
}

/// Per-page facts that need no interpretation.
#[derive(Clone, Debug, serde::Serialize, schemars::JsonSchema)]
pub struct PageFacts {
    pub rotation: i32,
    pub annotations: usize,
    /// `[x0, y0, x1, y1]` in PDF user space (y up), as written in the file.
    pub media_box: [f32; 4],
    pub crop_box: [f32; 4],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trim_box: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bleed_box: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art_box: Option<[f32; 4]>,
    /// `/Tabs`: the order Tab moves through its widgets (`row`, `column` or `structure`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabs: Option<String>,
    /// `/Dur`, seconds: how long the page stays up before an automatic advance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f32>,
    /// `/Trans`: the effect played on arrival at the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition: Option<TransitionFacts>,
}

/// The `/Trans` dictionary of a page (ISO 32000-2 Table 164), as written.
#[derive(Clone, Debug, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct TransitionFacts {
    /// `/S`: `Split`, `Blinds`, `Box`, `Wipe`, `Dissolve`, `Glitter`, `Replace`, `Fly`,
    /// `Push`, `Cover`, `Uncover` or `Fade`.
    pub style: String,
    /// `/D`, seconds (absent for `Replace`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f32>,
    /// `/Dm`: `H` or `V`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimension: Option<String>,
    /// `/M`: `I` or `O`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<String>,
    /// `/Di`: `0`, `90`, `180`, `270`, `315` or `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    /// `/SS`: Fly's start or end scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    /// `/B`: Fly's opaque patch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opaque: Option<bool>,
}

impl Inspector {
    /// A panic reading the file (a bug in the engine) is an error, not the end of the caller (the
    /// CLI, the MCP server); the panic hook has logged it.
    pub fn open(bytes: Arc<Bytes>, password: Option<&str>) -> Result<Self> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Self::read(bytes, password))).unwrap_or_else(|_| Err(bad_pdf("reading the document failed: an engine bug")))
    }

    fn read(bytes: Arc<Bytes>, password: Option<&str>) -> Result<Self> {
        let data: PdfData = bytes.clone().into();
        let pdf = Pdf::new_with_password(data, password.unwrap_or("")).map_err(|e| match e {
            LoadPdfError::Decryption(DecryptionError::PasswordProtected) => Error::new(ErrorKind::Encrypted, "the document is password-protected"),
            LoadPdfError::Decryption(e) => Error::new(ErrorKind::Encrypted, format!("cannot decrypt the document: {e:?}")),
            LoadPdfError::Invalid => bad_pdf("not a PDF the engine can read"),
        })?;
        if pdf.pages().is_empty() {
            return Err(bad_pdf("the document has no pages the engine can read"));
        }
        // The pages where reader-core's open puts them: the first and last looked up, then kept in
        // their places (`Pages::settle`), not the full walk's when a page between can't be read.
        let pages = pdf.pages();
        let _ = (pages.get(0), pages.get(pages.len() - 1));
        pages.settle();
        let page_ids = pdf.pages().iter().enumerate().filter_map(|(i, p)| p.raw().obj_id().map(|id| (id, i))).collect();
        Ok(Self { pdf: Arc::new(pdf), bytes, page_ids, dests: OnceLock::new(), ocg_visibility: None })
    }

    /// The parsed PDF shared by this inspector (for opening a `reader_core::Document` without
    /// parsing the file a second time).
    pub fn engine_pdf(&self) -> Arc<Pdf> {
        self.pdf.clone()
    }

    /// Reading the file reader-core has open (`reader_core::Document::engine_pdf`): nothing read
    /// or decrypted again, the pages those it draws, edits included. Whether it took a password
    /// isn't known here (`Security::user_password` says no).
    pub fn from_engine(pdf: Arc<Pdf>) -> Self {
        let bytes = Arc::new(Bytes::Shared(pdf.data().clone()));
        let page_ids = pdf.pages().iter().enumerate().filter_map(|(i, p)| p.raw().obj_id().map(|id| (id, i))).collect();
        Self { pdf, bytes, page_ids, dests: OnceLock::new(), ocg_visibility: None }
    }

    /// Reading an open `reader_core::Document` with its current layer visibility: edits and
    /// toggled layers match what the document currently renders.
    pub fn from_document(doc: &reader_core::Document) -> Option<Self> {
        let mut insp = Self::from_engine(doc.engine_pdf()?);
        insp.ocg_visibility = doc.engine_ocg_visibility();
        Some(insp)
    }

    pub fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    pub(crate) fn page(&self, i: usize) -> Result<&Page<'_>> {
        self.pdf.pages().get(i).ok_or_else(|| Error::page(i, self.page_count()))
    }

    pub(crate) fn catalog(&self) -> Option<Dict<'_>> {
        self.pdf.xref().get::<Dict<'_>>(self.pdf.xref().root_id())
    }

    pub(crate) fn get<'a>(&'a self, m: MaybeRef<Object<'a>>) -> Option<Object<'a>> {
        match m {
            MaybeRef::Ref(r) => self.pdf.xref().get::<Object<'_>>(r.into()),
            MaybeRef::NotRef(o) => Some(o),
        }
    }

    /// Every 128 pages of a walk, hand mapped file pages back (see `EditDoc::relax`).
    pub(crate) fn relax(&self, i: usize) {
        if i % 128 == 127 {
            self.bytes.release_all();
        }
    }

    pub(crate) fn page_index(&self, id: ObjectIdentifier) -> Option<usize> {
        self.page_ids.get(&id).copied()
    }

    /// Facts about a page that need no interpretation.
    pub fn page_facts(&self, i: usize) -> Result<PageFacts> {
        let p = self.page(i)?;
        let b = |r: hayro_interpret::hayro_syntax::object::Rect| [r.x0.min(r.x1) as f32, r.y0.min(r.y1) as f32, r.x0.max(r.x1) as f32, r.y0.max(r.y1) as f32].map(|v| crate::util::r2(v as f64));
        // /Dur and /Trans belong to the page object itself (ISO 32000-2 Table 30): a parent's
        // entries are another page's timing and are not inherited.
        let raw = p.raw();
        let duration = raw.get::<f32>(b"Dur").filter(|d| d.is_finite());
        let transition = raw.get::<Dict<'_>>(b"Trans").map(|t| {
            let style = t.get::<Name<'_>>(b"S").map(|n| n.as_str().to_string());
            let style = match style.as_deref() {
                Some("R") | None => "Replace".to_string(),
                Some(other) => other.to_string(),
            };
            let direction = match t.get::<Object<'_>>(b"Di") {
                Some(Object::Number(n)) => Some(format!("{}", n.as_f64() as i64)),
                Some(Object::Name(n)) => Some(n.as_str().to_string()),
                _ => None,
            };
            TransitionFacts {
                style,
                duration: t.get::<f32>(b"D").filter(|d| d.is_finite()),
                dimension: t.get::<Name<'_>>(b"Dm").map(|n| n.as_str().to_string()),
                motion: t.get::<Name<'_>>(b"M").map(|n| n.as_str().to_string()),
                direction,
                scale: t.get::<f32>(b"SS").filter(|s| s.is_finite()),
                opaque: t.get::<bool>(b"B"),
            }
        });
        Ok(PageFacts {
            rotation: p.raw().get::<i32>(b"Rotate").unwrap_or(0).rem_euclid(360),
            annotations: p.raw().get::<Array<'_>>(b"Annots").map(|a| a.raw_iter().count()).unwrap_or(0),
            media_box: b(p.media_box()),
            crop_box: b(p.crop_box()),
            trim_box: raw.get::<hayro_interpret::hayro_syntax::object::Rect>(b"TrimBox").map(b),
            bleed_box: raw.get::<hayro_interpret::hayro_syntax::object::Rect>(b"BleedBox").map(b),
            art_box: raw.get::<hayro_interpret::hayro_syntax::object::Rect>(b"ArtBox").map(b),
            tabs: name(p.raw(), b"Tabs").map(|t| match t.as_str() {
                "R" => "row".to_string(),
                "C" => "column".to_string(),
                "S" => "structure".to_string(),
                other => other.to_string(),
            }),
            duration,
            transition,
        })
    }
}

/// `f` for pages `0..n` on all cores, results in page order.
pub(crate) fn par_pages<R: Send>(n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map(|t| t.get()).unwrap_or(4).min(n.div_ceil(32)).max(1);
    if threads == 1 {
        return (0..n).map(f).collect();
    }
    let chunk = n.div_ceil(threads);
    reader_core::par::scope(|s| {
        let handles: Vec<_> = (0..threads).map(|t| {
            let f = &f;
            s.spawn(move || (t * chunk..((t + 1) * chunk).min(n)).map(f).collect::<Vec<R>>())
        }).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
    })
}

/// The page-space transform of a page: PDF user space to the displayed page, y down.
pub(crate) fn page_transform(p: &Page<'_>) -> Affine {
    p.initial_transform(true).to_kurbo()
}

pub(crate) fn apply(t: Affine, x: f64, y: f64) -> Point {
    let q = t * kurbo::Point::new(x, y);
    Point::new(q.x as f32, q.y as f32)
}

/// A user-space rectangle in page space.
pub(crate) fn user_rect(t: Affine, r: [f64; 4]) -> Rect {
    let mut out = Rect::EMPTY;
    for (x, y) in [(r[0], r[1]), (r[2], r[1]), (r[2], r[3]), (r[0], r[3])] {
        out.add_point(apply(t, x, y));
    }
    out
}

pub(crate) fn rect_of(d: &Dict<'_>, key: &[u8]) -> Option<[f64; 4]> {
    let a = d.get::<Array<'_>>(key)?;
    let v: Vec<f64> = a.iter::<f64>().collect();
    if v.len() < 4 {
        return None;
    }
    Some([v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
}

/// QuadPoints (8 numbers per quad, in the order the spec's writers use: top-left, top-right,
/// bottom-left, bottom-right) as page-space quads.
pub(crate) fn quads_of(t: Affine, d: &Dict<'_>) -> Vec<Quad> {
    let Some(a) = d.get::<Array<'_>>(b"QuadPoints") else { return vec![] };
    let v: Vec<f64> = a.iter::<f64>().collect();
    v.as_chunks::<8>().0.iter().map(|c| Quad { points: [apply(t, c[0], c[1]), apply(t, c[2], c[3]), apply(t, c[6], c[7]), apply(t, c[4], c[5])] }).collect()
}

pub(crate) fn name(d: &Dict<'_>, key: &[u8]) -> Option<String> {
    d.get::<Name<'_>>(key).map(|n| String::from_utf8_lossy(&n).into_owned())
}

pub(crate) fn text(d: &Dict<'_>, key: &[u8]) -> Option<String> {
    d.get::<PdfString<'_>>(key).map(|s| decode_text(&s)).filter(|s| !s.is_empty())
}

pub(crate) fn date(d: &Dict<'_>, key: &[u8]) -> Option<String> {
    d.get::<PdfString<'_>>(key).map(|s| pdf_date(&String::from_utf8_lossy(&s)))
}

pub(crate) fn id_str(id: ObjectIdentifier) -> String {
    format!("{} {}", id.obj_number, id.gen_number)
}

/// A PDF object as JSON, for raw dumps: names as `/Name`, references as `{"ref": "12 0"}`
/// (not followed), streams as their dictionary plus `length`.
pub(crate) fn to_json(o: &Object<'_>, depth: usize) -> serde_json::Value {
    use serde_json::Value;
    if depth > 8 {
        return Value::String("…".into());
    }
    match o {
        Object::Null(_) => Value::Null,
        Object::Boolean(b) => Value::Bool(*b),
        Object::Number(n) => {
            let f = n.as_f64();
            if f.fract() == 0.0 && f.abs() < 1e15 { Value::from(f as i64) } else { serde_json::Number::from_f64((f * 1e4).round() / 1e4).map(Value::Number).unwrap_or(Value::Null) }
        }
        Object::String(s) => {
            let b: &[u8] = s;
            let printable = b.starts_with(&[0xFE, 0xFF]) || b.iter().all(|&c| c >= 0x20 || matches!(c, b'\n' | b'\r' | b'\t'));
            if printable { Value::String(decode_text(b)) } else { serde_json::json!({ "hex": b.iter().map(|c| format!("{c:02x}")).collect::<String>() }) }
        }
        Object::Name(n) => Value::String(format!("/{}", String::from_utf8_lossy(n))),
        Object::Array(a) => Value::Array(a.raw_iter().map(|m| maybe_json(&m, depth + 1)).collect()),
        Object::Dict(d) => dict_json(d, depth),
        Object::Stream(s) => {
            let mut v = dict_json(s.dict(), depth);
            if let Value::Object(m) = &mut v {
                m.insert("stream_length".into(), Value::from(s.raw_data().len()));
            }
            v
        }
    }
}

pub(crate) fn dict_json(d: &Dict<'_>, depth: usize) -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for (k, v) in d.entries() {
        m.insert(String::from_utf8_lossy(&k).into_owned(), maybe_json(&v, depth + 1));
    }
    serde_json::Value::Object(m)
}

fn maybe_json(m: &MaybeRef<Object<'_>>, depth: usize) -> serde_json::Value {
    match m {
        MaybeRef::Ref(r) => serde_json::json!({ "ref": format!("{} {}", r.obj_number, r.gen_number) }),
        MaybeRef::NotRef(o) => to_json(o, depth),
    }
}

/// The trailer's `/Encrypt N G R` (the parser keeps the trailer private; trailers and
/// cross-reference stream dictionaries sit at the end of the file).
/// Linearized files carry a full trailer near the start instead.
pub(crate) fn find_encrypt_ref(data: &[u8]) -> Option<ObjectIdentifier> {
    let find = |region: &[u8]| -> Option<ObjectIdentifier> {
        let pos = region.windows(8).rposition(|w| w == b"/Encrypt")?;
        let after = &region[pos + 8..];
        let end = after.iter().take(48).position(|&c| c == b'R')?;
        let rest = String::from_utf8_lossy(&after[..end]);
        let mut it = rest.split_whitespace();
        let n: u32 = it.next()?.parse().ok()?;
        let g: i32 = it.next()?.parse().ok()?;
        Some(ObjectIdentifier::new(n, g))
    };
    find(&data[data.len().saturating_sub(256 * 1024)..]).or_else(|| find(&data[..data.len().min(64 * 1024)]))
}