fn webp_chunk<'a>(bytes: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let (header, rest) = bytes.split_at_checked(8)?;
    let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
    let (data, tail) = rest.split_at_checked(size)?;
    *bytes = tail.get(size % 2..)?;
    Some((&header[..4], data))
}

fn check_vp8(data: &[u8], width: u32, height: u32) -> Option<()> {
    let side = |a, b| u32::from(u16::from_le_bytes([a, b]) & 0x3fff);
    let header = data.get(..10)?;
    (side(header[6], header[7]) == width && side(header[8], header[9]) == height).then_some(())
}

pub(super) fn check_webp_frames(bytes: &[u8], width: u32, height: u32) -> Option<()> {
    let mut chunks = bytes.get(12..)?;
    while !chunks.is_empty() {
        let (tag, data) = webp_chunk(&mut chunks)?;
        match tag {
            b"VP8 " => check_vp8(data, width, height)?,
            b"ANMF" => {
                let (header, mut frame) = data.split_at_checked(16)?;
                let side = |a, b, c| u32::from_le_bytes([a, b, c, 0]) + 1;
                let w = side(header[6], header[7], header[8]);
                let h = side(header[9], header[10], header[11]);
                if w > width || h > height {
                    return None;
                }
                match webp_chunk(&mut frame)? {
                    (b"VP8 ", payload) => check_vp8(payload, w, h)?,
                    (b"VP8L", _) => {}
                    (b"ALPH", _) => {
                        let (b"VP8 ", payload) = webp_chunk(&mut frame)? else {
                            return None;
                        };
                        check_vp8(payload, w, h)?;
                    }
                    _ => return None,
                }
            }
            _ => {}
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::check_webp_frames;

    #[test]
    fn lossy_webp_headers_must_fit_their_canvas_and_animation_frame() {
        let riff = b"RIFF\0\0\0\0WEBP";
        let vp8 = b"VP8 \x0a\0\0\0\x70\x01\x00\x9d\x01\x2a\x04\0\x03\0";
        let still = [riff.as_slice(), vp8].concat();
        assert!(check_webp_frames(&still, 4, 3).is_some());
        assert!(check_webp_frames(&still, 3, 3).is_none());

        let mut frame = [0; 16];
        frame[6] = 3;
        frame[9] = 2;
        let animation = [riff.as_slice(), b"ANMF\x22\0\0\0", &frame, vp8].concat();
        assert!(check_webp_frames(&animation, 8, 8).is_some());
        assert!(check_webp_frames(&animation, 2, 2).is_none());
        let mut mismatch = animation;
        mismatch[26] = 2;
        assert!(check_webp_frames(&mismatch, 8, 8).is_none());
    }
}
