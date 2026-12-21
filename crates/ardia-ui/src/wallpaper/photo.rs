use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use ardia_fs::opened_file::{Links, read_regular};
use ardia_theme::RgbaColor;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage, RgbaImage};

use crate::primitives::web_image;

const SOURCE_BYTES: u64 = 64 * 1024 * 1024;
const DECODE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_SIDE: u32 = 2560;
const MAX_JPEG: usize = 3 * 1024 * 1024;

pub(crate) fn scene(morning: bool) -> &'static [u8] {
    if morning {
        include_bytes!("../../assets/meadow/morning-laptop-1625.webp")
    } else {
        include_bytes!("../../assets/meadow/dawn-laptop-1920.webp")
    }
}

pub(crate) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() > MAX_JPEG {
        return None;
    }
    let format = match image::guess_format(bytes).ok()? {
        ImageFormat::Jpeg if bytes.ends_with(&[0xff, 0xd9]) => ImageFormat::Jpeg,
        ImageFormat::WebP if bytes == scene(false) || bytes == scene(true) => ImageFormat::WebP,
        _ => return None,
    };
    let (w, h) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .ok()?;
    (w.min(h) > 0 && w.max(h) <= MAX_SIDE).then_some((w, h))
}

pub(crate) fn import(path: &Path) -> Result<Vec<u8>> {
    let bytes = read_regular(path, SOURCE_BYTES, Links::Follow)
        .context("Choose a readable picture up to 64 MB.")?;
    normalize(&bytes)
}

fn normalize(bytes: &[u8]) -> Result<Vec<u8>> {
    let heif = matches!(
        bytes.get(4..12),
        Some(b"ftypheic" | b"ftypheix" | b"ftypmif1")
    );
    let image = match image::guess_format(bytes).ok() {
        Some(format @ (ImageFormat::Jpeg | ImageFormat::Png)) => {
            let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(DECODE_BYTES);
            reader.limits(limits);
            let mut decoder = reader.into_decoder()?;
            let (w, h) = decoder.dimensions();
            ensure!(
                w.min(h) > 0
                    && u64::from(w) * u64::from(h) <= 32_000_000
                    && decoder.total_bytes() <= DECODE_BYTES,
                "This picture is too large."
            );
            let orientation = decoder.orientation()?;
            let mut image = DynamicImage::from_decoder(decoder)?;
            if w.max(h) > MAX_SIDE {
                image = image.thumbnail(MAX_SIDE, MAX_SIDE);
            }
            image.apply_orientation(orientation);
            image
        }
        Some(ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Tiff) => native_thumbnail(bytes)?,
        _ if heif => native_thumbnail(bytes)?,
        _ => bail!("Choose a supported picture such as a JPEG or PNG."),
    };
    let rgb = if image.color().has_alpha() {
        let rgba = image.into_rgba8();
        RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
            let [r, g, b, a] = rgba.get_pixel(x, y).0;
            image::Rgb([r, g, b].map(|c| ((u16::from(c) * u16::from(a) + 127) / 255) as u8))
        })
    } else {
        image.into_rgb8()
    };
    for quality in [87, 65, 42] {
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, quality).encode_image(&rgb)?;
        if jpeg.len() <= MAX_JPEG {
            return Ok(jpeg);
        }
    }
    bail!("Choose a smaller picture.")
}

fn native_thumbnail(bytes: &[u8]) -> Result<DynamicImage> {
    web_image::thumbnail(bytes, MAX_SIDE)
        .map(DynamicImage::ImageRgba8)
        .context("Choose a supported picture up to 4096 pixels on each side.")
}

pub(crate) fn palette(bytes: &[u8]) -> Option<([u32; 2], bool)> {
    dimensions(bytes)?;
    let sample = web_image::thumbnail(bytes, ardia_theme::icon_theme::MAX_THEME_SIDE as u32)?;
    tones(&sample)
}

#[derive(Default)]
struct Bucket {
    count: u32,
    sum: [u32; 3],
}

impl Bucket {
    fn color(&self) -> RgbaColor {
        let [r, g, b] = self.sum.map(|c| ((c + self.count / 2) / self.count) as u8);
        RgbaColor::rgb8(r, g, b)
    }
}

fn tones(sample: &RgbaImage) -> Option<([u32; 2], bool)> {
    let mut buckets = BTreeMap::<_, Bucket>::new();
    let mut total = 0;
    for pixel in sample.pixels() {
        let [r, g, b, a] = pixel.0;
        if a == 0 {
            continue;
        }
        let key = [r, g, b].map(|channel| channel >> 5);
        let bucket = buckets.entry(key).or_default();
        bucket.count += 1;
        for (sum, channel) in bucket.sum.iter_mut().zip([r, g, b]) {
            *sum += u32::from(channel);
        }
        total += 1;
    }
    let primary = buckets.values().rev().max_by_key(|b| b.count)?.color();
    let origin = primary.to_oklab();
    let mut accent = primary;
    let mut best = 0.0;
    let mut light = 0;
    for bucket in buckets.values() {
        let color = bucket.color();
        if color.is_light() {
            light += bucket.count;
        }
        if bucket.count * 1000 < 15 * total {
            continue;
        }
        let lab = color.to_oklab();
        let distance = (lab.l - origin.l)
            .hypot(lab.a - origin.a)
            .hypot(lab.b - origin.b);
        let score = (bucket.count as f32).sqrt() * distance * (0.12 + lab.a.hypot(lab.b));
        if distance >= 0.1 && score > best {
            best = score;
            accent = color;
        }
    }
    Some((
        [primary.to_u32() >> 8, accent.to_u32() >> 8],
        light * 2 < total,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        RgbImage::new(width, height)
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn orientation_is_baked_into_pixels_without_carrying_exif() {
        let mut source = encoded(12, 8, ImageFormat::Jpeg);
        let exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        source.splice(2..2, exif.iter().copied());
        let jpeg = normalize(&source).unwrap();
        assert_eq!(dimensions(&jpeg), Some((8, 12)));
        assert!(!jpeg.windows(4).any(|bytes| bytes == b"Exif"));
    }

    #[test]
    fn only_bounded_photos_can_be_imported_and_restored() {
        assert!(import(Path::new(env!("CARGO_MANIFEST_DIR"))).is_err());
        assert!(normalize(b"<svg/>").is_err());
        assert!(normalize(&encoded(8193, 1, ImageFormat::Png)).is_err());
        let large = encoded(3840, 48, ImageFormat::Jpeg);
        assert!(dimensions(&large).is_none());
        let smaller = normalize(&large).unwrap();
        assert_eq!(dimensions(&smaller), Some((MAX_SIDE, 32)));
        assert!(dimensions(&smaller[..smaller.len() - 2]).is_none());
        for morning in [false, true] {
            assert!(palette(scene(morning)).is_some());
        }
    }

    #[test]
    fn dominant_tones_outweigh_a_single_bright_star() {
        let night = RgbaImage::from_fn(10, 10, |x, y| match (x, y) {
            (9, 9) => image::Rgba([255; 4]),
            (_, 8..=9) => image::Rgba([11, 47, 79, 255]),
            _ => image::Rgba([7, 11, 17, 255]),
        });
        let look = Some(([0x070b11, 0x0b2f4f], true));
        assert_eq!(tones(&night), look);
        assert_eq!(tones(&image::imageops::flip_vertical(&night)), look);
        let white = RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]));
        assert_eq!(tones(&white), Some(([0xffffff; 2], false)));
        assert!(tones(&RgbaImage::new(2, 2)).is_none());
    }
}
