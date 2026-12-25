use crate::edit::{edit_doc, result};
use crate::rpc::{self, Params, RpcError, RpcResult};
use crate::{DocState, Engine, check_page};
use reader_ops::edit::picture::{self, ImageData, PlaceOpts};
use reader_ops::edit::{EditDoc, Op};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

const MAX_PICTURE_BYTES: u64 = 256 * 1024 * 1024;
const SHARE_OF_PAGE: f64 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Jpeg,
    Png,
    Webp,
    Gif,
    Tiff,
    Heic,
}

fn kind_of(bytes: &[u8]) -> Option<Kind> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(Kind::Jpeg);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(Kind::Png);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(Kind::Gif);
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return Some(Kind::Tiff);
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()) {
        return Some(Kind::Webp);
    }
    let brand = (bytes.get(4..8) == Some(b"ftyp".as_slice()))
        .then(|| bytes.get(8..12))
        .flatten()?;
    matches!(
        brand,
        b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"mif1" | b"msf1"
    )
    .then_some(Kind::Heic)
}

fn exif_quarter_turns(jpeg: &[u8]) -> u32 {
    let mut at = 2;
    while let Some(&[0xff, marker, high, low]) = jpeg.get(at..at + 4) {
        if marker == 0xda {
            return 0;
        }
        let len = usize::from(u16::from_be_bytes([high, low]));
        let Some(segment) = jpeg.get(at + 4..at + 2 + len.max(2)) else {
            return 0;
        };
        if marker == 0xe1
            && let Some(tiff) = segment.strip_prefix(b"Exif\0\0")
        {
            return match orientation(tiff) {
                Some(3 | 4) => 2,
                Some(5 | 6) => 1,
                Some(7 | 8) => 3,
                _ => 0,
            };
        }
        at += 2 + len.max(2);
    }
    0
}

fn orientation(tiff: &[u8]) -> Option<u16> {
    let big = match tiff.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let short = |at: usize| -> Option<u16> {
        let b: [u8; 2] = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    };
    let b: [u8; 4] = tiff.get(4..8)?.try_into().ok()?;
    let start = if big {
        u32::from_be_bytes(b)
    } else {
        u32::from_le_bytes(b)
    } as usize;
    (0..usize::from(short(start)?)).find_map(|entry| {
        let at = start.checked_add(2 + entry * 12)?;
        (short(at)? == 0x0112).then(|| short(at + 8)).flatten()
    })
}

fn webp_to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder =
        image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let (width, height) = decoder.dimensions();
    let size = decoder
        .output_buffer_size()
        .filter(|size| *size as u64 <= MAX_PICTURE_BYTES)
        .ok_or("the picture is too large")?;
    let mut pixels = vec![0; size];
    decoder.read_image(&mut pixels).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(if decoder.has_alpha() {
        png::ColorType::Rgba
    } else {
        png::ColorType::Rgb
    });
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer
        .write_image_data(&pixels)
        .map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(target_os = "macos")]
mod system {
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    pub fn convert(path: &Path, format: &str, turns: u32) -> Result<Option<Vec<u8>>, String> {
        let out = std::env::temp_dir().join(format!(
            "ardia-darkline-{}-{}.{format}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut command = Command::new("/usr/bin/sips");
        command.args(["-s", "format", format]);
        if format == "jpeg" {
            command.args(["-s", "formatOptions", "92"]);
        }
        if turns % 4 != 0 {
            command.args(["-r", &(turns % 4 * 90).to_string()]);
        }
        let status = command
            .arg(path)
            .arg("--out")
            .arg(&out)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        let bytes = std::fs::read(&out);
        let _ = std::fs::remove_file(&out);
        if !status.success() {
            return Err("it may be damaged".to_string());
        }
        bytes.map(Some).map_err(|e| e.to_string())
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    use std::path::Path;

    pub fn convert(_: &Path, _: &str, _: u32) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }
}

fn unreadable(name: &str, why: &str) -> RpcError {
    RpcError::new(
        rpc::UNSUPPORTED,
        format!("“{name}” can't be read as a picture: {why}."),
    )
}

pub fn load(path: &Path) -> Result<ImageData, RpcError> {
    let about = |e: std::io::Error| {
        RpcError::io(std::io::Error::new(
            e.kind(),
            format!("{}: {e}", path.display()),
        ))
    };
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("image.png")
        .to_string();
    let meta = std::fs::metadata(path).map_err(about)?;
    if !meta.is_file() || meta.len() > MAX_PICTURE_BYTES {
        return Err(unreadable(&name, "it isn't a file of a usable size"));
    }
    let bytes = std::fs::read(path).map_err(about)?;
    let kind = kind_of(&bytes)
        .ok_or_else(|| unreadable(&name, "use JPEG, PNG, WebP, GIF, TIFF or HEIC"))?;
    let convert = |format: &str, turns: u32| {
        system::convert(path, format, turns).map_err(|why| unreadable(&name, &why))
    };
    let bytes = match kind {
        Kind::Png => bytes,
        Kind::Jpeg => match exif_quarter_turns(&bytes) {
            0 => bytes,
            turns => convert("jpeg", turns)?.unwrap_or(bytes),
        },
        Kind::Webp => webp_to_png(&bytes).map_err(|why| unreadable(&name, &why))?,
        Kind::Gif | Kind::Tiff => convert("png", 0)?.ok_or_else(|| {
            unreadable(
                &name,
                "GIF and TIFF pictures work only on a Mac, so save it as PNG or JPEG first",
            )
        })?,
        Kind::Heic => {
            let upright = convert("jpeg", 0)?.ok_or_else(|| {
                unreadable(
                    &name,
                    "HEIC photos work only on a Mac, so save it as JPEG first",
                )
            })?;
            match exif_quarter_turns(&upright) {
                0 => upright,
                turns => convert("jpeg", turns)?.unwrap_or(upright),
            }
        }
    };
    Ok(ImageData {
        name,
        bytes: Arc::new(bytes),
    })
}

fn fitted(natural: [f64; 2], page: [f64; 2], at: [f64; 2]) -> [f64; 4] {
    let scale = (page[0] * SHARE_OF_PAGE / natural[0].max(1.0))
        .min(page[1] * SHARE_OF_PAGE / natural[1].max(1.0))
        .min(1.0);
    let size = [
        (natural[0] * scale).clamp(8.0, page[0].max(8.0)),
        (natural[1] * scale).clamp(8.0, page[1].max(8.0)),
    ];
    let place =
        |axis: usize| (at[axis] - size[axis] / 2.0).clamp(0.0, (page[axis] - size[axis]).max(0.0));
    let (x, y) = (place(0), place(1));
    [x, y, x + size[0], y + size[1]]
}

fn contained(natural: [f64; 2], frame: [f64; 4]) -> [f64; 4] {
    let room = [frame[2] - frame[0], frame[3] - frame[1]];
    let scale = (room[0] / natural[0].max(1.0)).min(room[1] / natural[1].max(1.0));
    let size = [natural[0] * scale, natural[1] * scale];
    let x = frame[0] + (room[0] - size[0]) / 2.0;
    let y = frame[1] + (room[1] - size[1]) / 2.0;
    [x, y, x + size[0], y + size[1]]
}

pub fn insert(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let page = p.usize("page")?;
    let opacity = p.opt_f64("opacity").map(|v| v.clamp(0.05, 1.0));
    let image = load(Path::new(p.str("imagePath")?))?;
    let mut st = shared.lock().unwrap();
    check_page(&st.view, page)?;
    let rect = match p.get("rect") {
        Some(_) if p.bool("contain") => contained(
            picture::natural_size(&image.name, &image.bytes)?,
            crate::layout_ops::upright_rect(p, "rect")?,
        ),
        Some(_) => crate::layout_ops::upright_rect(p, "rect")?,
        None => {
            let size = st.view.page_size(page)?;
            let natural = picture::natural_size(&image.name, &image.bytes)?;
            fitted(
                natural,
                [f64::from(size.w), f64::from(size.h)],
                p.point("at")?,
            )
        }
    };
    let (id, _) = reader_ops::edit::annots::stamp();
    crate::edit::apply_op(
        engine,
        &mut st,
        Op::AddImage {
            page,
            rect,
            image,
            id: id.clone(),
            opts: PlaceOpts {
                opacity,
                ..PlaceOpts::default()
            },
        },
        vec![page],
    )?;
    let mut out = result(&st, &[page], None);
    out["imageId"] = json!(id);
    out["rect"] = xywh(rect);
    Ok(out)
}

fn xywh(r: [f64; 4]) -> Value {
    json!([r[0], r[1], r[2] - r[0], r[3] - r[1]])
}

pub fn placed(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let page = p.usize("page")?;
    let mut st = shared.lock().unwrap();
    check_page(&st.view, page)?;
    let edit = edit_doc(&mut st)?;
    let images: Vec<Value> = picture::placed(edit, page)?
        .into_iter()
        .map(|image| json!({ "id": image.id, "rect": xywh(image.rect) }))
        .collect();
    let redactions: Vec<Value> = redactions(edit)
        .into_iter()
        .filter(|found| found.page == page)
        .map(|found| {
            json!({
                "step": found.step,
                "rects": found.rects.into_iter().map(xywh).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({ "page": page, "images": images, "redactions": redactions }))
}

pub struct Redaction {
    pub step: u64,
    pub page: usize,
    pub rects: Vec<[f64; 4]>,
}

pub fn redactions(edit: &EditDoc) -> Vec<Redaction> {
    let mut found = Vec::new();
    for (op, &step) in edit.history().iter().zip(edit.marks()) {
        match op {
            Op::Redact { areas, .. } => found.extend(areas.iter().map(|(page, rects)| Redaction {
                step,
                page: *page,
                rects: rects.clone(),
            })),
            Op::AddMarkup { .. }
            | Op::EditMarkup { .. }
            | Op::DeleteAnnots { .. }
            | Op::SetAnnotRect { .. }
            | Op::AddSignature { .. }
            | Op::SetFields { .. }
            | Op::AddImage { .. }
            | Op::MoveImage { .. }
            | Op::RemoveImage { .. }
            | Op::Draw { .. }
            | Op::Stamp { .. }
            | Op::StampImage { .. }
            | Op::HeaderFooter { .. }
            | Op::AddTextLayer { .. } => {}
            _ => found.clear(),
        }
    }
    found
}

pub fn refuse_unsaved_pictures(
    edit: &EditDoc,
    areas: &[(usize, Vec<[f64; 4]>)],
) -> Result<(), RpcError> {
    let refused = || {
        RpcError::new(
            rpc::UNSUPPORTED,
            "Save the PDF before redacting over a picture you just added, so its pixels are removed too.",
        )
    };
    let mut added = Vec::new();
    for op in edit.history() {
        match op {
            Op::AddImage { id, .. } => added.push(id.as_str()),
            Op::StampImage { .. } => return Err(refused()),
            _ => {}
        }
    }
    if added.is_empty() {
        return Ok(());
    }
    for (page, rects) in areas {
        for image in picture::placed(edit, *page)? {
            let [x0, y0, x1, y1] = image.rect;
            if added.contains(&image.id.as_str())
                && rects
                    .iter()
                    .any(|r| r[0] < x1 && r[2] > x0 && r[1] < y1 && r[3] > y0)
            {
                return Err(refused());
            }
        }
    }
    Ok(())
}

pub fn drop_redaction(engine: &Arc<Engine>, p: &Params<'_>) -> RpcResult {
    let shared = engine.doc(p)?;
    let step = p
        .get("step")
        .and_then(Value::as_u64)
        .ok_or_else(|| RpcError::params("`step` must name a redaction"))?;
    let mut st = shared.lock().unwrap();
    let pages = without_redaction(&mut st, step)?;
    crate::edit::refresh(engine, &mut st)?;
    Ok(result(&st, &pages, None))
}

fn without_redaction(st: &mut DocState, step: u64) -> Result<Vec<usize>, RpcError> {
    let edit = edit_doc(st)?;
    let mut pages: Vec<usize> = redactions(edit)
        .into_iter()
        .filter(|found| found.step == step)
        .map(|found| found.page)
        .collect();
    pages.sort_unstable();
    pages.dedup();
    let index = edit
        .marks()
        .iter()
        .position(|mark| *mark == step)
        .filter(|_| !pages.is_empty())
        .ok_or_else(|| {
            RpcError::new(
                rpc::UNSUPPORTED,
                "That redaction can only be taken back with Undo.",
            )
        })?;
    let next = edit.without(index)?;
    let before = std::mem::replace(edit, next);
    st.done.push(crate::Step::Swap {
        pages: pages.clone(),
        other: Box::new(before),
    });
    st.undone.clear();
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exif(value: u8, big: bool) -> Vec<u8> {
        let mut tiff = if big {
            b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec()
        } else {
            b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec()
        };
        tiff.push(value);
        tiff.extend([0; 6]);
        let mut out = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xe1];
        out.extend(((tiff.len() + 8) as u16).to_be_bytes());
        out.extend(b"Exif\0\0");
        out.extend(tiff);
        out
    }

    #[test]
    fn a_photo_is_turned_the_way_its_camera_was_held() {
        for big in [true, false] {
            for (value, turns) in [(1, 0), (3, 2), (6, 1), (8, 3), (9, 0)] {
                assert_eq!(exif_quarter_turns(&exif(value, big)), turns, "{value}");
            }
        }
        let whole = exif(6, true);
        for end in 0..whole.len() {
            exif_quarter_turns(&whole[..end]);
        }
        assert_eq!(exif_quarter_turns(&[0xff, 0xd8, 0xff, 0xe1, 0, 0]), 0);
    }

    #[test]
    fn pictures_are_told_apart_by_their_bytes() {
        assert_eq!(kind_of(&[0xff, 0xd8, 0xff, 0xe0]), Some(Kind::Jpeg));
        assert_eq!(kind_of(b"GIF89a.."), Some(Kind::Gif));
        assert_eq!(kind_of(b"RIFF\0\0\0\0WEBPVP8 "), Some(Kind::Webp));
        assert_eq!(kind_of(b"\0\0\0\x18ftypheic"), Some(Kind::Heic));
        assert_eq!(kind_of(b"\0\0\0\x18ftypisom"), None);
        assert_eq!(kind_of(b"%PDF-1.7"), None);
        assert_eq!(kind_of(b""), None);
    }

    #[test]
    fn a_dropped_picture_lands_under_the_pointer_and_stays_on_the_page() {
        let page = [600.0, 800.0];
        assert_eq!(
            fitted([100.0, 50.0], page, [300.0, 400.0]),
            [250.0, 375.0, 350.0, 425.0]
        );
        let big = fitted([6000.0, 3000.0], page, [0.0, 0.0]);
        assert_eq!(big, [0.0, 0.0, 360.0, 180.0]);
        let corner = fitted([200.0, 200.0], page, [9999.0, 9999.0]);
        assert_eq!(corner, [400.0, 600.0, 600.0, 800.0]);
        assert_eq!(
            contained([200.0, 100.0], [100.0, 100.0, 200.0, 300.0]),
            [100.0, 175.0, 200.0, 225.0]
        );
    }
}
