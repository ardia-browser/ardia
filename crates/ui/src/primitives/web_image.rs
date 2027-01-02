use image::{ImageFormat, RgbaImage};

#[cfg_attr(target_os = "macos", path = "web_image/macos.rs")]
mod platform;

pub const MAX_SOURCE_SIDE: u32 = 4096;
pub const OVER_BUDGET: &str = "image_decode_over_budget";

pub fn thumbnail(bytes: &[u8], max_side: u32) -> Option<RgbaImage> {
    if bytes.is_empty() || max_side == 0 {
        return None;
    }
    let max_side = max_side.min(MAX_SOURCE_SIDE);
    if image::guess_format(bytes).ok() == Some(ImageFormat::Bmp) {
        return through_crate(bytes, max_side, ImageFormat::Bmp);
    }
    platform::thumbnail(bytes, max_side)
}

fn through_crate(bytes: &[u8], max_side: u32, format: ImageFormat) -> Option<RgbaImage> {
    let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_dimensions()
        .ok()?;
    if !fits_source(width, height) {
        return over_budget();
    }
    platform::check_frames(bytes, format, width, height)?;
    decode_bounded(bytes, max_side, format, width, height)
}

pub fn fit_within(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    if max_side == 0 || width == 0 || height == 0 {
        return (0, 0);
    }
    if width <= max_side && height <= max_side {
        return (width, height);
    }
    let scale = f64::from(max_side) / f64::from(width.max(height));
    let fit = |extent: u32| ((f64::from(extent) * scale).round() as u32).clamp(1, max_side);
    (fit(width), fit(height))
}

struct AxisSpan {
    first: usize,
    end: usize,
    first_weight: u64,
    last_weight: u64,
}

fn axis_spans(src: u32, dst: u32) -> Vec<AxisSpan> {
    let src64 = u64::from(src);
    let dst64 = u64::from(dst);
    (0..dst)
        .map(|d| {
            let start = u64::from(d) * src64;
            let end_pos = u64::from(d + 1) * src64;
            let first = (start / dst64) as usize;
            let end = (end_pos.div_ceil(dst64) as usize).min(src as usize);
            if end <= first + 1 {
                AxisSpan {
                    first,
                    end: first + 1,
                    first_weight: src64,
                    last_weight: 0,
                }
            } else {
                let first_weight = (first as u64 + 1) * dst64 - start;
                let last_weight = end_pos - (end as u64 - 1) * dst64;
                AxisSpan {
                    first,
                    end,
                    first_weight,
                    last_weight,
                }
            }
        })
        .collect()
}

#[inline]
fn add_weighted_pixel(acc: &mut [u64; 4], pixel: &[u8], weight: u64) {
    let a = u64::from(pixel[3]);
    if a != 0 {
        let wa = weight * a;
        acc[0] += wa * u64::from(pixel[0]);
        acc[1] += wa * u64::from(pixel[1]);
        acc[2] += wa * u64::from(pixel[2]);
        acc[3] += wa;
    }
}

pub fn downscale_rgba(raster: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    let (src_w, src_h) = raster.dimensions();
    if width == 0 || height == 0 || src_w == 0 || src_h == 0 {
        return RgbaImage::new(width, height);
    }
    if width == src_w && height == src_h {
        return raster.clone();
    }
    let src_raw = raster.as_raw();
    let stride = (src_w as usize) * 4;
    let dst_w64 = u64::from(width);
    let dst_h64 = u64::from(height);
    let total_weight = u64::from(src_w) * u64::from(src_h);
    let half_total = total_weight / 2;
    let x_spans = axis_spans(src_w, width);
    let y_spans = axis_spans(src_h, height);
    let mut row_acc = vec![[0u64; 4]; width as usize];
    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    for (dy, y_span) in y_spans.iter().enumerate() {
        row_acc.fill([0; 4]);
        for sy in y_span.first..y_span.end {
            let wy = if sy == y_span.first {
                y_span.first_weight
            } else if sy + 1 == y_span.end {
                y_span.last_weight
            } else {
                dst_h64
            };
            let src_line = &src_raw[sy * stride..(sy + 1) * stride];
            for (span, dst) in x_spans.iter().zip(row_acc.iter_mut()) {
                let mut acc = [0u64; 4];
                add_weighted_pixel(
                    &mut acc,
                    &src_line[span.first * 4..span.first * 4 + 4],
                    span.first_weight,
                );
                if span.end > span.first + 1 {
                    let mid_start = (span.first + 1) * 4;
                    let mid_end = (span.end - 1) * 4;
                    if mid_start < mid_end {
                        let mut mid = [0u64; 4];
                        for &[r, g, b, a] in src_line[mid_start..mid_end].as_chunks::<4>().0 {
                            let a = u64::from(a);
                            mid[0] += a * u64::from(r);
                            mid[1] += a * u64::from(g);
                            mid[2] += a * u64::from(b);
                            mid[3] += a;
                        }
                        acc[0] += mid[0] * dst_w64;
                        acc[1] += mid[1] * dst_w64;
                        acc[2] += mid[2] * dst_w64;
                        acc[3] += mid[3] * dst_w64;
                    }
                    add_weighted_pixel(&mut acc, &src_line[mid_end..mid_end + 4], span.last_weight);
                }
                dst[0] += acc[0] * wy;
                dst[1] += acc[1] * wy;
                dst[2] += acc[2] * wy;
                dst[3] += acc[3] * wy;
            }
        }
        let dst_line = &mut out[dy * (width as usize) * 4..(dy + 1) * (width as usize) * 4];
        for (dx, &[r, g, b, a]) in row_acc.iter().enumerate() {
            let out_a = ((a + half_total) / total_weight).min(255) as u8;
            if out_a == 0 || a == 0 {
                continue;
            }
            let half_a = a / 2;
            let off = dx * 4;
            dst_line[off] = ((r + half_a) / a).min(255) as u8;
            dst_line[off + 1] = ((g + half_a) / a).min(255) as u8;
            dst_line[off + 2] = ((b + half_a) / a).min(255) as u8;
            dst_line[off + 3] = out_a;
        }
    }
    RgbaImage::from_raw(width, height, out).unwrap_or_else(|| RgbaImage::new(width, height))
}

fn decode_bounded(
    bytes: &[u8],
    max_side: u32,
    format: ImageFormat,
    width: u32,
    height: u32,
) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    limits.max_alloc = Some(u64::from(width) * u64::from(height) * 8 + (1 << 20));
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let (w, h) = (decoded.width(), decoded.height());
    if w == 0 || h == 0 {
        return None;
    }
    if w <= max_side && h <= max_side {
        return Some(decoded.into_rgba8());
    }
    let (target_w, target_h) = fit_within(w, h, max_side);
    if !decoded.color().has_alpha() {
        return Some(decoded.thumbnail_exact(target_w, target_h).into_rgba8());
    }
    let rgba = decoded.into_rgba8();
    Some(downscale_rgba(&rgba, target_w, target_h))
}

fn over_budget() -> Option<RgbaImage> {
    telemetry::counts::count(OVER_BUDGET);
    None
}

fn fits_source(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width <= MAX_SOURCE_SIDE && height <= MAX_SOURCE_SIDE
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    pub(super) fn encoded(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([200, 40, 10, 255]),
        ))
        .to_rgb8()
        .write_to(&mut out, format)
        .unwrap();
        out.into_inner()
    }

    #[test]
    fn a_web_image_becomes_a_thumbnail_no_larger_than_asked() {
        let small = thumbnail(&encoded(16, 8, image::ImageFormat::Png), 64).expect("decoded");
        assert_eq!(small.dimensions(), (16, 8));
        assert_eq!(small.get_pixel(3, 3).0[3], 255);
        let wide = thumbnail(&encoded(1000, 250, image::ImageFormat::Png), 64).expect("decoded");
        assert_eq!(wide.width().max(wide.height()), 64);
        let jpeg = thumbnail(&encoded(300, 300, image::ImageFormat::Jpeg), 32).expect("decoded");
        assert_eq!(jpeg.dimensions(), (32, 32));
        let bmp = thumbnail(&encoded(100, 50, image::ImageFormat::Bmp), 20).expect("decoded");
        assert_eq!(bmp.dimensions(), (20, 10));
    }

    #[test]
    fn a_web_image_past_the_source_budget_is_never_decoded() {
        let header_only = &encoded(8, 8, image::ImageFormat::Png)[..33];
        assert!(
            thumbnail(header_only, 64).is_none(),
            "an image whose header reads but whose pixels don't is refused, not a crash"
        );
        let mut garbled = encoded(64, 64, image::ImageFormat::Png);
        let end = garbled.len();
        for byte in &mut garbled[41..end - 12] {
            *byte = 0x5a;
        }
        assert!(thumbnail(&garbled, 64).is_none_or(|shown| shown.width() <= 64));
        assert!(thumbnail(b"GIF89a", 64).is_none());
        assert!(thumbnail(&[0, 0, 1, 0, 1, 0], 64).is_none());
        for format in [image::ImageFormat::Png, image::ImageFormat::WebP] {
            let huge = encoded(MAX_SOURCE_SIDE + 1, 1, format);
            assert!(thumbnail(&huge, 64).is_none());
        }
        assert!(thumbnail(b"not an image", 64).is_none());
        assert!(thumbnail(&[], 64).is_none());
    }

    #[test]
    fn thumbnail_keeps_transparent_edges_free_of_dark_fringes() {
        let source = RgbaImage::from_fn(256, 256, |x, y| {
            if (42..214).contains(&x) && (70..186).contains(&y) {
                image::Rgba([234, 51, 35, 255])
            } else {
                image::Rgba([0, 0, 0, 0])
            }
        });
        let mut png = Cursor::new(Vec::new());
        source.write_to(&mut png, ImageFormat::Png).unwrap();
        let small = thumbnail(png.get_ref(), 64).expect("decoded");
        assert_eq!(small.dimensions(), (64, 64));
        assert_eq!(small.get_pixel(0, 0).0[3], 0);
        assert_eq!(small.get_pixel(32, 32).0, [234, 51, 35, 255]);
        let mut antialiased_edges = 0;
        for pixel in small.pixels() {
            let [r, g, b, a] = pixel.0;
            if a > 0 && a < 255 {
                antialiased_edges += 1;
            }
            if a >= 16 {
                assert!(r >= 220, "a dark fringe crept in: {:?}", pixel.0);
                assert!(g <= 70 && b <= 55, "{:?}", pixel.0);
            }
        }
        assert!(antialiased_edges > 0);
    }

    #[test]
    fn downscale_rgba_handles_exact_fractional_uniform_and_edge_dimensions() {
        assert_eq!(
            downscale_rgba(&RgbaImage::new(0, 0), 8, 8).dimensions(),
            (8, 8)
        );
        assert_eq!(
            downscale_rgba(&RgbaImage::new(8, 8), 0, 8).dimensions(),
            (0, 8)
        );
        let uniform = RgbaImage::from_pixel(96, 96, image::Rgba([200, 100, 50, 128]));
        let shrunk = downscale_rgba(&uniform, 64, 64);
        assert_eq!(shrunk.dimensions(), (64, 64));
        assert!(shrunk.pixels().all(|pixel| pixel.0 == [200, 100, 50, 128]));
        let upscaled = downscale_rgba(
            &RgbaImage::from_pixel(3, 3, image::Rgba([10, 20, 30, 255])),
            4,
            4,
        );
        assert_eq!(upscaled.dimensions(), (4, 4));
        assert!(upscaled.pixels().all(|pixel| pixel.0 == [10, 20, 30, 255]));
    }

    #[test]
    fn downscale_rgba_applies_exact_fractional_weights_on_both_axes() {
        let rgb = [
            image::Rgba([255, 0, 0, 255]),
            image::Rgba([0, 255, 0, 255]),
            image::Rgba([0, 0, 255, 255]),
        ];
        let horiz = RgbaImage::from_fn(3, 1, |x, _| rgb[x as usize]);
        let shrunk_x = downscale_rgba(&horiz, 2, 1);
        assert_eq!(shrunk_x.dimensions(), (2, 1));
        assert_eq!(shrunk_x.get_pixel(0, 0).0, [170, 85, 0, 255]);
        assert_eq!(shrunk_x.get_pixel(1, 0).0, [0, 85, 170, 255]);

        let vert = RgbaImage::from_fn(1, 3, |_, y| rgb[y as usize]);
        let shrunk_y = downscale_rgba(&vert, 1, 2);
        assert_eq!(shrunk_y.dimensions(), (1, 2));
        assert_eq!(shrunk_y.get_pixel(0, 0).0, [170, 85, 0, 255]);
        assert_eq!(shrunk_y.get_pixel(0, 1).0, [0, 85, 170, 255]);

        let five = [
            image::Rgba([255, 0, 0, 255]),
            image::Rgba([0, 255, 0, 255]),
            image::Rgba([0, 0, 255, 255]),
            image::Rgba([255, 255, 0, 255]),
            image::Rgba([0, 255, 255, 255]),
        ];
        let horiz_five = RgbaImage::from_fn(5, 1, |x, _| five[x as usize]);
        let shrunk_x5 = downscale_rgba(&horiz_five, 2, 1);
        assert_eq!(shrunk_x5.get_pixel(0, 0).0, [102, 102, 51, 255]);
        assert_eq!(shrunk_x5.get_pixel(1, 0).0, [102, 204, 153, 255]);

        let vert_five = RgbaImage::from_fn(1, 5, |_, y| five[y as usize]);
        let shrunk_y5 = downscale_rgba(&vert_five, 1, 2);
        assert_eq!(shrunk_y5.get_pixel(0, 0).0, [102, 102, 51, 255]);
        assert_eq!(shrunk_y5.get_pixel(0, 1).0, [102, 204, 153, 255]);
    }

    #[test]
    fn decode_bounded_shrinks_opaque_before_rgba_and_premultiplies_alpha() {
        let rgb_png = encoded(128, 64, ImageFormat::Png);
        let opaque = decode_bounded(&rgb_png, 32, ImageFormat::Png, 128, 64).expect("decoded");
        assert_eq!(opaque.dimensions(), (32, 16));
        assert!(opaque.pixels().all(|pixel| pixel.0 == [200, 40, 10, 255]));

        let small_rgb = encoded(16, 8, ImageFormat::Png);
        let kept = decode_bounded(&small_rgb, 32, ImageFormat::Png, 16, 8).expect("decoded");
        assert_eq!(kept.dimensions(), (16, 8));
        assert!(kept.pixels().all(|pixel| pixel.0 == [200, 40, 10, 255]));

        let source = RgbaImage::from_fn(128, 128, |x, y| {
            if (21..107).contains(&x) && (35..93).contains(&y) {
                image::Rgba([234, 51, 35, 255])
            } else {
                image::Rgba([0, 0, 0, 0])
            }
        });
        let mut rgba_png = Cursor::new(Vec::new());
        source.write_to(&mut rgba_png, ImageFormat::Png).unwrap();
        let alpha =
            decode_bounded(rgba_png.get_ref(), 32, ImageFormat::Png, 128, 128).expect("decoded");
        assert_eq!(alpha.dimensions(), (32, 32));
        assert_eq!(alpha.get_pixel(0, 0).0[3], 0);
        assert_eq!(alpha.get_pixel(16, 16).0, [234, 51, 35, 255]);
        let mut antialiased = 0;
        for pixel in alpha.pixels() {
            let [r, g, b, a] = pixel.0;
            if a > 0 && a < 255 {
                antialiased += 1;
            }
            if a >= 16 {
                assert!(r >= 220, "a dark fringe crept in: {:?}", pixel.0);
                assert!(g <= 70 && b <= 55, "{:?}", pixel.0);
            }
        }
        assert!(antialiased > 0);
    }
}
