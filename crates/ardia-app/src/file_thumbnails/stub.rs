use super::*;

pub const MAX_SOURCE_BYTES: u64 = 32 * 1024 * 1024;

pub(super) fn dataless(_: &std::fs::Metadata) -> bool {
    false
}

pub(super) fn read_bounded(file: std::fs::File, size: u64) -> Result<Vec<u8>, ThumbFailure> {
    use std::io::Read as _;

    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    file.take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ThumbFailure::Unreadable)?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err(ThumbFailure::TooLarge);
    }
    Ok(bytes)
}

pub(super) fn decode_bgra(
    file: std::fs::File,
    size: u64,
    longest: u32,
) -> Result<image::RgbaImage, ThumbFailure> {
    let bytes = read_bounded(file, size)?;
    let bytes = bytes.as_slice();
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    let reader_of = || {
        image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| ThumbFailure::Undecodable)
    };
    let (width, height) = reader_of()?
        .into_dimensions()
        .map_err(|_| ThumbFailure::Undecodable)?;
    within_pixel_budget((u64::from(width), u64::from(height)))?;
    let mut reader = reader_of()?;
    reader.limits(limits);
    let decoded = reader.decode().map_err(|_| ThumbFailure::Undecodable)?;
    let shrunk = decoded.thumbnail(longest, longest).to_rgba8();
    Ok(ardia_ui::content::drag_card::bgra_from_rgba(shrunk))
}
