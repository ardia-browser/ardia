use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use ardia_state::profiles::{ICON_IMAGE_MAX, icon_image_payload_ok};
use ardia_state::windows::ToastKind;
use ardia_state::{Action, ProfileId, ProfilePatch, WindowId};
use base64::Engine as _;
use gpui::{AnyElement, IntoElement, ObjectFit, Styled, StyledImage, img};
use image::{DynamicImage, ImageFormat, RgbaImage};

use crate::host::UiHost;
use crate::primitives::favicon::render_image_from_rgba;
use crate::scale::px;

pub const SIDE: u32 = 256;
pub const MAX_FILE: u64 = 20 * 1024 * 1024;

thread_local! {
    static CACHE: RefCell<HashMap<String, Option<Arc<gpui::RenderImage>>>> =
        RefCell::new(HashMap::new());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageProblem {
    Unreadable,
    TooLarge,
    Unsupported,
    Damaged,
}

impl ImageProblem {
    pub fn message(self) -> &'static str {
        match self {
            ImageProblem::Unreadable => "That image couldn't be read.",
            ImageProblem::TooLarge => "That image is too large.",
            ImageProblem::Unsupported => "Use a PNG, JPEG, HEIC, WebP, or SVG image.",
            ImageProblem::Damaged => "That image is damaged.",
        }
    }
}

pub fn process_path(path: &Path) -> Result<String, ImageProblem> {
    let meta = std::fs::metadata(path).map_err(|_| ImageProblem::Unreadable)?;
    if !meta.is_file() {
        return Err(ImageProblem::Unreadable);
    }
    if meta.len() > MAX_FILE {
        return Err(ImageProblem::TooLarge);
    }
    let bytes = std::fs::read(path).map_err(|_| ImageProblem::Unreadable)?;
    process_bytes(&bytes)
}

pub fn process_bytes(bytes: &[u8]) -> Result<String, ImageProblem> {
    if bytes.is_empty() {
        return Err(ImageProblem::Damaged);
    }
    if bytes.len() as u64 > MAX_FILE {
        return Err(ImageProblem::TooLarge);
    }
    let raster = decode(bytes)?;
    let square = square_crop(raster);
    let sized = downscale(square);
    encode_png(&sized)
}

pub fn apply_path(host: &dyn UiHost, profile: &ProfileId, path: &Path) -> Result<(), ImageProblem> {
    let payload = process_path(path)?;
    apply_payload(host, profile, Some(payload));
    Ok(())
}

pub fn apply_payload(host: &dyn UiHost, profile: &ProfileId, payload: Option<String>) {
    host.dispatch(Action::UpdateProfile {
        profile: profile.clone(),
        patch: ProfilePatch {
            icon_image: Some(payload),
            ..ProfilePatch::default()
        },
    });
}

pub fn choose_icon(host: &dyn UiHost, profile: &ProfileId, icon: Option<String>) {
    host.dispatch(Action::UpdateProfile {
        profile: profile.clone(),
        patch: ProfilePatch {
            icon: Some(icon),
            icon_image: Some(None),
            ..ProfilePatch::default()
        },
    });
}

pub fn toast_problem(host: &dyn UiHost, window: WindowId, problem: ImageProblem) {
    host.dispatch(Action::PushToast {
        window,
        toast: crate::popovers::toast::toast(
            problem.message(),
            ToastKind::Error,
            None,
            crate::sidebar::motion_clock::now_ms(),
        ),
    });
}

pub fn picture(payload: &str) -> Option<Arc<gpui::RenderImage>> {
    CACHE.with(|cache| {
        if let Some(hit) = cache.borrow().get(payload) {
            return hit.clone();
        }
        let decoded = decode_stored(payload);
        cache
            .borrow_mut()
            .insert(payload.to_owned(), decoded.clone());
        decoded
    })
}

pub fn badge_image(payload: &str, size: f32) -> Option<AnyElement> {
    let image = picture(payload)?;
    Some(
        img(image)
            .size(px(size))
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
    )
}

fn decode(bytes: &[u8]) -> Result<RgbaImage, ImageProblem> {
    if looks_like_svg(bytes) {
        return raster_svg(bytes);
    }
    if looks_like_heic(bytes) {
        return crate::primitives::web_image::thumbnail(
            bytes,
            crate::primitives::web_image::MAX_SOURCE_SIDE,
        )
        .ok_or(ImageProblem::Unsupported);
    }
    if !accepted_raster(bytes) {
        return Err(ImageProblem::Unsupported);
    }
    crate::primitives::web_image::thumbnail(bytes, crate::primitives::web_image::MAX_SOURCE_SIDE)
        .ok_or(ImageProblem::Damaged)
}

fn accepted_raster(bytes: &[u8]) -> bool {
    matches!(
        image::guess_format(bytes).ok(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    )
}

fn looks_like_heic(bytes: &[u8]) -> bool {
    bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && matches!(
            &bytes[8..12],
            b"heic" | b"heix" | b"heif" | b"mif1" | b"msf1"
        )
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
}

fn raster_svg(bytes: &[u8]) -> Result<RgbaImage, ImageProblem> {
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(bytes, &options).map_err(|_| ImageProblem::Damaged)?;
    let size = tree.size();
    let width = size.width();
    let height = size.height();
    if width <= 0.0 || height <= 0.0 {
        return Err(ImageProblem::Damaged);
    }
    let side = width.min(height);
    let scale = (SIDE as f32 / side).min(1.0);
    let out = ((side * scale).round() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(out, out).ok_or(ImageProblem::Damaged)?;
    let dx = (width - side) / 2.0;
    let dy = (height - side) / 2.0;
    let transform =
        resvg::tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, -dx * scale, -dy * scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let mut pixels = Vec::with_capacity((out * out * 4) as usize);
    for pixel in pixmap.pixels() {
        let alpha = pixel.alpha();
        if alpha == 0 {
            pixels.extend_from_slice(&[0, 0, 0, 0]);
        } else if alpha == 255 {
            pixels.extend_from_slice(&[pixel.red(), pixel.green(), pixel.blue(), 255]);
        } else {
            let unpremultiply = |channel: u8| {
                ((u32::from(channel) * 255 + u32::from(alpha) / 2) / u32::from(alpha)).min(255)
                    as u8
            };
            pixels.extend_from_slice(&[
                unpremultiply(pixel.red()),
                unpremultiply(pixel.green()),
                unpremultiply(pixel.blue()),
                alpha,
            ]);
        }
    }
    RgbaImage::from_raw(out, out, pixels).ok_or(ImageProblem::Damaged)
}

fn square_crop(image: RgbaImage) -> RgbaImage {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return image;
    }
    if width == height {
        return image;
    }
    let side = width.min(height);
    let x = (width - side) / 2;
    let y = (height - side) / 2;
    image::imageops::crop_imm(&image, x, y, side, side).to_image()
}

fn downscale(image: RgbaImage) -> RgbaImage {
    let side = image.width().max(image.height());
    if side <= SIDE {
        return image;
    }
    DynamicImage::ImageRgba8(image)
        .thumbnail(SIDE, SIDE)
        .to_rgba8()
}

fn encode_png(image: &RgbaImage) -> Result<String, ImageProblem> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image.clone())
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|_| ImageProblem::Damaged)?;
    let payload = base64::engine::general_purpose::STANDARD.encode(out.into_inner());
    if !icon_image_payload_ok(&payload) || payload.len() > ICON_IMAGE_MAX {
        return Err(ImageProblem::TooLarge);
    }
    Ok(payload)
}

fn decode_stored(payload: &str) -> Option<Arc<gpui::RenderImage>> {
    stored_raster(payload).map(render_image_from_rgba)
}

fn stored_raster(payload: &str) -> Option<RgbaImage> {
    if !icon_image_payload_ok(payload) {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .ok()?;
    if image::guess_format(&bytes).ok() != Some(ImageFormat::Png) {
        return None;
    }
    let raster = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let (width, height) = raster.dimensions();
    (width > 0 && height > 0 && width == height && width <= SIDE).then_some(raster)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn raster(width: u32, height: u32, paint: impl Fn(u32, u32) -> [u8; 4]) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| Rgba(paint(x, y)))
    }

    fn encode(image: RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    }

    fn stored(payload: &str) -> RgbaImage {
        stored_raster(payload).expect("stored png")
    }

    #[test]
    fn a_square_image_keeps_its_pixels_and_downscales_when_large() {
        let small = encode(raster(32, 32, |_, _| [10, 20, 30, 255]), ImageFormat::Png);
        let payload = process_bytes(&small).unwrap();
        let shown = stored(&payload);
        assert_eq!(shown.dimensions(), (32, 32));
        assert_eq!(shown.get_pixel(4, 4).0, [10, 20, 30, 255]);
        let large = encode(raster(400, 400, |_, _| [1, 2, 3, 255]), ImageFormat::Png);
        let payload = process_bytes(&large).unwrap();
        assert_eq!(stored(&payload).dimensions(), (SIDE, SIDE));
    }

    #[test]
    fn landscape_and_portrait_images_are_center_cropped_to_square() {
        let landscape = encode(
            raster(80, 40, |x, _| {
                if (20..60).contains(&x) {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            }),
            ImageFormat::Png,
        );
        let shown = stored(&process_bytes(&landscape).unwrap());
        assert_eq!(shown.dimensions(), (40, 40));
        assert_eq!(shown.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(shown.get_pixel(39, 20).0, [255, 0, 0, 255]);
        let portrait = encode(
            raster(40, 80, |_, y| {
                if (20..60).contains(&y) {
                    [0, 255, 0, 255]
                } else {
                    [0, 0, 255, 255]
                }
            }),
            ImageFormat::Jpeg,
        );
        let shown = stored(&process_bytes(&portrait).unwrap());
        assert_eq!(shown.dimensions(), (40, 40));
        assert!(shown.get_pixel(20, 0).0[1] > 200);
        assert!(shown.get_pixel(20, 39).0[1] > 200);
    }

    #[test]
    fn transparent_pixels_survive_and_opaque_images_stay_opaque() {
        let clear = encode(
            raster(16, 16, |x, y| {
                if x < 8 && y < 8 {
                    [255, 0, 0, 0]
                } else {
                    [0, 255, 0, 255]
                }
            }),
            ImageFormat::Png,
        );
        let payload = process_bytes(&clear).unwrap();
        assert_eq!(stored(&payload).get_pixel(0, 0).0[3], 0);
        assert_eq!(stored(&payload).get_pixel(15, 15).0[3], 255);
        let solid = encode(raster(16, 16, |_, _| [9, 9, 9, 255]), ImageFormat::WebP);
        let payload = process_bytes(&solid).unwrap();
        assert!(stored(&payload).pixels().all(|pixel| pixel.0[3] == 255));
    }

    #[test]
    fn svg_is_rasterized_and_center_cropped() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect width="80" height="40" fill="#ff0000"/></svg>"##;
        let shown = stored(&process_bytes(svg).unwrap());
        assert_eq!(shown.dimensions(), (40, 40));
        assert_eq!(shown.get_pixel(20, 20).0[0], 255);
        assert_eq!(shown.get_pixel(20, 20).0[3], 255);
    }

    #[test]
    fn unsupported_and_damaged_files_are_rejected() {
        assert_eq!(process_bytes(b""), Err(ImageProblem::Damaged));
        assert_eq!(
            process_bytes(b"not an image"),
            Err(ImageProblem::Unsupported)
        );
        assert_eq!(
            process_bytes(b"GIF89a............"),
            Err(ImageProblem::Unsupported)
        );
        let mut png = encode(raster(8, 8, |_, _| [1, 2, 3, 255]), ImageFormat::Png);
        png.truncate(20);
        assert_eq!(process_bytes(&png), Err(ImageProblem::Damaged));
        assert!(picture("@@@").is_none());
        assert!(stored_raster("abcd").is_none());
    }

    #[test]
    fn a_missing_or_huge_file_is_rejected() {
        assert_eq!(
            process_path(Path::new("/no/such/ardia-profile-icon.png")),
            Err(ImageProblem::Unreadable)
        );
        let dir = std::env::temp_dir().join(format!("ardia-icon-image-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("too-big.png");
        std::fs::write(&path, vec![0; (MAX_FILE as usize) + 1]).unwrap();
        assert_eq!(process_path(&path), Err(ImageProblem::TooLarge));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn heic_that_cannot_be_decoded_is_rejected() {
        let mut heic = encode(raster(8, 8, |_, _| [4, 5, 6, 255]), ImageFormat::Jpeg);
        if heic.len() >= 12 {
            heic[4..8].copy_from_slice(b"ftyp");
            heic[8..12].copy_from_slice(b"heic");
        }
        assert!(looks_like_heic(&heic));
        assert_eq!(process_bytes(&heic), Err(ImageProblem::Unsupported));
    }
}
