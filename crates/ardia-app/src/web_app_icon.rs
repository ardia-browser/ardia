use image::imageops::{self, FilterType};
use image::{ImageFormat, RgbaImage};
use resvg::tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};
use std::io::Cursor;

const SIZES: [(&[u8; 4], u32); 7] = [
    (b"icp4", 16),
    (b"icp5", 32),
    (b"icp6", 64),
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic09", 512),
    (b"ic10", 1024),
];

const TILE_INSET: f32 = 0.098;
const TILE_RADIUS: f32 = 0.18;
const FAVICON_BOX: f32 = 0.5;
const KAPPA: f32 = 0.552_284_8;

pub fn icns(favicon: Option<&[u8]>) -> Option<Vec<u8>> {
    let favicon = favicon.and_then(|bytes| image::load_from_memory(bytes).ok());
    let favicon = favicon
        .map(|image| image.to_rgba8())
        .filter(|image| image.width() > 0 && image.height() > 0);
    let mut body = Vec::new();
    for (kind, side) in SIZES {
        let mut png = Vec::new();
        tile(favicon.as_ref(), side)?
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .ok()?;
        body.extend_from_slice(kind);
        body.extend_from_slice(&u32::try_from(png.len() + 8).ok()?.to_be_bytes());
        body.extend_from_slice(&png);
    }
    let mut file = Vec::with_capacity(body.len() + 8);
    file.extend_from_slice(b"icns");
    file.extend_from_slice(&u32::try_from(body.len() + 8).ok()?.to_be_bytes());
    file.extend_from_slice(&body);
    Some(file)
}

fn tile(favicon: Option<&RgbaImage>, side: u32) -> Option<RgbaImage> {
    let size = side as f32;
    let mut pixmap = Pixmap::new(side, side)?;
    let inset = size * TILE_INSET;
    let tile = Rect::from_xywh(inset, inset, size - inset * 2.0, size - inset * 2.0)?;
    let mut paint = Paint::default();
    let shade = if favicon.is_some() { 0.97 } else { 0.36 };
    paint.set_color(Color::from_rgba(shade, shade, shade, 1.0)?);
    pixmap.fill_path(
        &rounded(tile, size * TILE_RADIUS)?,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    if favicon.is_none() {
        globe(&mut pixmap, size)?;
    }
    let mut out = RgbaImage::new(side, side);
    for (target, source) in out.pixels_mut().zip(pixmap.pixels()) {
        let color = source.demultiply();
        target.0 = [color.red(), color.green(), color.blue(), color.alpha()];
    }
    if let Some(favicon) = favicon {
        let fit = (size * FAVICON_BOX / favicon.width().max(favicon.height()) as f32).max(0.0);
        let width = ((favicon.width() as f32 * fit).round() as u32).max(1);
        let height = ((favicon.height() as f32 * fit).round() as u32).max(1);
        let scaled = imageops::resize(favicon, width, height, FilterType::Lanczos3);
        imageops::overlay(
            &mut out,
            &scaled,
            i64::from((side - width.min(side)) / 2),
            i64::from((side - height.min(side)) / 2),
        );
    }
    Some(out)
}

fn rounded(rect: Rect, radius: f32) -> Option<resvg::tiny_skia::Path> {
    let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let c = radius * (1.0 - KAPPA);
    let mut path = PathBuilder::new();
    path.move_to(left + radius, top);
    path.line_to(right - radius, top);
    path.cubic_to(right - c, top, right, top + c, right, top + radius);
    path.line_to(right, bottom - radius);
    path.cubic_to(right, bottom - c, right - c, bottom, right - radius, bottom);
    path.line_to(left + radius, bottom);
    path.cubic_to(left + c, bottom, left, bottom - c, left, bottom - radius);
    path.line_to(left, top + radius);
    path.cubic_to(left, top + c, left + c, top, left + radius, top);
    path.close();
    path.finish()
}

fn globe(pixmap: &mut Pixmap, size: f32) -> Option<()> {
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    let stroke = Stroke {
        width: size * 0.035,
        ..Stroke::default()
    };
    let middle = size / 2.0;
    let radius = size * 0.22;
    let circle = PathBuilder::from_circle(middle, middle, radius)?;
    let meridian = PathBuilder::from_oval(Rect::from_xywh(
        middle - radius * 0.45,
        middle - radius,
        radius * 0.9,
        radius * 2.0,
    )?)?;
    let mut equator = PathBuilder::new();
    equator.move_to(middle - radius, middle);
    equator.line_to(middle + radius, middle);
    let equator = equator.finish()?;
    for path in [circle, meridian, equator] {
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(file: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        assert_eq!(&file[..4], b"icns");
        assert_eq!(
            u32::from_be_bytes(file[4..8].try_into().unwrap()) as usize,
            file.len()
        );
        let mut found = Vec::new();
        let mut at = 8;
        while at < file.len() {
            let length = u32::from_be_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
            found.push((
                file[at..at + 4].try_into().unwrap(),
                file[at + 8..at + length].to_vec(),
            ));
            at += length;
        }
        found
    }

    fn red_favicon() -> Vec<u8> {
        let mut png = Vec::new();
        RgbaImage::from_pixel(16, 16, image::Rgba([220, 20, 20, 255]))
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        png
    }

    #[test]
    fn every_size_is_a_png_of_its_side() {
        let file = icns(Some(&red_favicon())).unwrap();
        let found = entries(&file);
        assert_eq!(found.len(), SIZES.len());
        for ((kind, png), (expected, side)) in found.iter().zip(SIZES) {
            assert_eq!(kind, expected);
            let decoded = image::load_from_memory(png).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (side, side));
        }
    }

    #[test]
    fn the_favicon_sits_in_the_middle_of_a_light_tile() {
        let file = icns(Some(&red_favicon())).unwrap();
        let (_, png) = entries(&file).pop().unwrap();
        let big = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(big.get_pixel(512, 512).0, [220, 20, 20, 255]);
        assert_eq!(big.get_pixel(200, 512).0, [247, 247, 247, 255]);
        assert_eq!(big.get_pixel(5, 5).0[3], 0);
    }

    #[test]
    fn a_missing_or_broken_favicon_draws_a_globe_on_a_dark_tile() {
        for favicon in [None, Some(&b"not an image"[..])] {
            let file = icns(favicon).unwrap();
            let (_, png) = entries(&file).pop().unwrap();
            let big = image::load_from_memory(&png).unwrap().to_rgba8();
            assert_eq!(big.get_pixel(200, 512).0, [92, 92, 92, 255]);
            assert_eq!(big.get_pixel(512, 512 - 225).0[0], 255);
        }
    }
}
