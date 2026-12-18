use image::{ImageFormat, RgbaImage};

pub fn thumbnail(bytes: &[u8], max_side: u32) -> Option<RgbaImage> {
    let format = image::guess_format(bytes).ok()?;
    match format {
        ImageFormat::Ico => ico_thumbnail(bytes, max_side),
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP => {
            super::through_crate(bytes, max_side, format)
        }
        _ => None,
    }
}

fn ico_thumbnail(bytes: &[u8], max_side: u32) -> Option<RgbaImage> {
    let count = u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?);
    let entries = bytes.get(6..)?.get(..usize::from(count) * 16)?;
    let mut largest = None;
    let mut area = 0;
    for entry in entries.as_chunks::<16>().0 {
        let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        let frame = bytes.get(offset..)?;
        if !frame.starts_with(b"\x89PNG\r\n\x1a\n") {
            continue;
        }
        let length = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let side = |n| if n == 0 { 256 } else { u32::from(n) };
        let (width, height) = (side(entry[0]), side(entry[1]));
        if width * height > area {
            largest = Some((frame.get(..length)?, width, height));
            area = width * height;
        }
    }
    match largest {
        Some((png, width, height)) => {
            super::decode_bounded(png, max_side, ImageFormat::Png, width, height)
        }
        None => super::through_crate(bytes, max_side, ImageFormat::Ico),
    }
}

#[cfg(test)]
mod tests {
    use image::ImageFormat;

    use super::super::{tests::encoded, thumbnail};

    #[test]
    fn embedded_png_must_fit_the_ico_directory_entry() {
        let mut ico = encoded(16, 16, ImageFormat::Ico);
        assert_eq!(thumbnail(&ico, 8).unwrap().dimensions(), (8, 8));
        ico[6] = 8;
        assert!(thumbnail(&ico, 8).is_none());
    }
}
