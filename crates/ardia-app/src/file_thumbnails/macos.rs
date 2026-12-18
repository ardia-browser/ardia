use super::*;

pub const MAX_SOURCE_BYTES: u64 = 128 * 1024 * 1024;

pub(super) fn dataless(meta: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt as _;

    const SF_DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & SF_DATALESS != 0
}

pub(super) struct SourceReader {
    file: std::fs::File,
    position: u64,
}

#[repr(C)]
pub(super) struct SequentialCallbacks {
    version: u32,
    get_bytes: unsafe extern "C" fn(*mut std::ffi::c_void, *mut std::ffi::c_void, usize) -> usize,
    skip_forward: unsafe extern "C" fn(*mut std::ffi::c_void, i64) -> i64,
    rewind: unsafe extern "C" fn(*mut std::ffi::c_void),
    release_info: unsafe extern "C" fn(*mut std::ffi::c_void),
}

pub(super) static SOURCE_CALLBACKS: SequentialCallbacks = SequentialCallbacks {
    version: 0,
    get_bytes: reader_get_bytes,
    skip_forward: reader_skip_forward,
    rewind: reader_rewind,
    release_info: reader_release,
};

pub(super) fn read_some(reader: &mut SourceReader, buffer: &mut [u8]) -> usize {
    use std::io::Read as _;

    let room = MAX_SOURCE_BYTES.saturating_sub(reader.position);
    let wanted = buffer
        .len()
        .min(usize::try_from(room).unwrap_or(usize::MAX));
    if wanted == 0 {
        return 0;
    }
    loop {
        match reader.file.read(&mut buffer[..wanted]) {
            Ok(read) => {
                reader.position += read as u64;
                return read;
            }
            Err(problem) if problem.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return 0,
        }
    }
}

pub(super) fn skip_some(reader: &mut SourceReader, count: i64) -> i64 {
    use std::io::Seek as _;

    let Ok(count) = u64::try_from(count) else {
        return 0;
    };
    let target = reader.position.saturating_add(count).min(MAX_SOURCE_BYTES);
    match reader.file.seek(std::io::SeekFrom::Start(target)) {
        Ok(at) => {
            let skipped = at.saturating_sub(reader.position);
            reader.position = at;
            i64::try_from(skipped).unwrap_or(0)
        }
        Err(_) => 0,
    }
}

pub(super) fn rewind_to_start(reader: &mut SourceReader) {
    use std::io::Seek as _;

    if reader.file.seek(std::io::SeekFrom::Start(0)).is_ok() {
        reader.position = 0;
    }
}

unsafe extern "C" fn reader_get_bytes(
    info: *mut std::ffi::c_void,
    buffer: *mut std::ffi::c_void,
    count: usize,
) -> usize {
    if info.is_null() || buffer.is_null() || count == 0 {
        return 0;
    }
    let reader = unsafe { &mut *info.cast::<SourceReader>() };
    let buffer = unsafe { std::slice::from_raw_parts_mut(buffer.cast::<u8>(), count) };
    read_some(reader, buffer)
}

unsafe extern "C" fn reader_skip_forward(info: *mut std::ffi::c_void, count: i64) -> i64 {
    if info.is_null() {
        return 0;
    }
    skip_some(unsafe { &mut *info.cast::<SourceReader>() }, count)
}

unsafe extern "C" fn reader_rewind(info: *mut std::ffi::c_void) {
    if !info.is_null() {
        rewind_to_start(unsafe { &mut *info.cast::<SourceReader>() });
    }
}

unsafe extern "C" fn reader_release(info: *mut std::ffi::c_void) {
    if !info.is_null() {
        drop(unsafe { Box::from_raw(info.cast::<SourceReader>()) });
    }
}

pub(super) fn decode_bgra(
    file: std::fs::File,
    _size: u64,
    longest: u32,
) -> Result<image::RgbaImage, ThumbFailure> {
    use std::ffi::c_void;
    use std::ptr;

    use objc2_core_foundation::{CGPoint, CGRect, CGSize};

    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" {
        static kCGImageSourceCreateThumbnailFromImageAlways: *const c_void;
        static kCGImageSourceCreateThumbnailWithTransform: *const c_void;
        static kCGImageSourceThumbnailMaxPixelSize: *const c_void;
        static kCGImageSourceShouldCache: *const c_void;
        static kCGImageSourceShouldCacheImmediately: *const c_void;
        static kCGImagePropertyPixelWidth: *const c_void;
        static kCGImagePropertyPixelHeight: *const c_void;
        fn CGImageSourceCreateWithDataProvider(
            provider: *const c_void,
            options: *const c_void,
        ) -> *mut c_void;
        fn CGImageSourceCopyPropertiesAtIndex(
            source: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *mut c_void;
        fn CGImageSourceCreateThumbnailAtIndex(
            source: *const c_void,
            index: usize,
            options: *const c_void,
        ) -> *mut c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: *const c_void;
        static kCFBooleanFalse: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *mut c_void;
        fn CFNumberCreate(
            allocator: *const c_void,
            the_type: isize,
            value_ptr: *const c_void,
        ) -> *mut c_void;
        fn CFDictionaryGetValue(dictionary: *const c_void, key: *const c_void) -> *const c_void;
        fn CFNumberGetValue(number: *const c_void, the_type: isize, value_ptr: *mut c_void)
        -> bool;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    #[allow(clashing_extern_declarations)]
    unsafe extern "C" {
        fn CGDataProviderCreateSequential(
            info: *mut c_void,
            callbacks: *const SequentialCallbacks,
        ) -> *mut c_void;
        fn CGDataProviderRelease(provider: *mut c_void);
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorSpaceRelease(space: *mut c_void);
        fn CGImageGetWidth(image: *mut c_void) -> usize;
        fn CGImageGetHeight(image: *mut c_void) -> usize;
        fn CGImageRelease(image: *mut c_void);
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *mut c_void,
            bitmap_info: u32,
        ) -> *mut c_void;
        fn CGContextDrawImage(ctx: *mut c_void, rect: CGRect, image: *mut c_void);
        fn CGContextRelease(ctx: *mut c_void);
    }

    const K_CF_NUMBER_SINT32: isize = 3;
    const K_CF_NUMBER_SINT64: isize = 4;
    const BGRA8_PREMULTIPLIED: u32 = 2 | (2 << 12);

    unsafe fn number_in(dictionary: *const c_void, key: *const c_void) -> Option<u64> {
        let number = unsafe { CFDictionaryGetValue(dictionary, key) };
        if number.is_null() {
            return None;
        }
        let mut value: i64 = 0;
        let read = unsafe { CFNumberGetValue(number, K_CF_NUMBER_SINT64, (&raw mut value).cast()) };
        read.then(|| u64::try_from(value).ok()).flatten()
    }

    unsafe fn source_pixels(source: *const c_void) -> Option<(u64, u64)> {
        let properties = unsafe { CGImageSourceCopyPropertiesAtIndex(source, 0, ptr::null()) };
        if properties.is_null() {
            return None;
        }
        let width = unsafe { number_in(properties, kCGImagePropertyPixelWidth) };
        let height = unsafe { number_in(properties, kCGImagePropertyPixelHeight) };
        unsafe { CFRelease(properties) };
        Some((width?, height?))
    }

    let longest = i32::try_from(longest).map_err(|_| ThumbFailure::Undecodable)?;
    let info = Box::into_raw(Box::new(SourceReader { file, position: 0 })).cast::<c_void>();
    unsafe {
        let provider = CGDataProviderCreateSequential(info, &raw const SOURCE_CALLBACKS);
        if provider.is_null() {
            reader_release(info);
            return Err(ThumbFailure::Undecodable);
        }
        let source = CGImageSourceCreateWithDataProvider(provider, ptr::null());
        CGDataProviderRelease(provider);
        if source.is_null() {
            return Err(ThumbFailure::Undecodable);
        }
        if let Err(failure) =
            source_pixels(source).map_or(Err(ThumbFailure::Undecodable), within_pixel_budget)
        {
            CFRelease(source);
            return Err(failure);
        }
        let size = CFNumberCreate(ptr::null(), K_CF_NUMBER_SINT32, (&raw const longest).cast());
        if size.is_null() {
            CFRelease(source);
            return Err(ThumbFailure::Undecodable);
        }
        let keys = [
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
            kCGImageSourceThumbnailMaxPixelSize,
            kCGImageSourceShouldCache,
            kCGImageSourceShouldCacheImmediately,
        ];
        let values = [
            kCFBooleanTrue,
            kCFBooleanTrue,
            size.cast_const(),
            kCFBooleanFalse,
            kCFBooleanTrue,
        ];
        let options = CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            keys.len() as isize,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        CFRelease(size);
        if options.is_null() {
            CFRelease(source);
            return Err(ThumbFailure::Undecodable);
        }
        let thumb = CGImageSourceCreateThumbnailAtIndex(source, 0, options);
        CFRelease(options);
        CFRelease(source);
        if thumb.is_null() {
            return Err(ThumbFailure::Undecodable);
        }
        let width = CGImageGetWidth(thumb);
        let height = CGImageGetHeight(thumb);
        let limit = MAX_THUMBNAIL_PIXELS as usize;
        if width == 0 || height == 0 || width > limit || height > limit {
            CGImageRelease(thumb);
            return Err(ThumbFailure::Undecodable);
        }
        let mut pixels = vec![0u8; width * height * 4];
        let space = CGColorSpaceCreateDeviceRGB();
        if space.is_null() {
            CGImageRelease(thumb);
            return Err(ThumbFailure::Undecodable);
        }
        let context = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            space,
            BGRA8_PREMULTIPLIED,
        );
        CGColorSpaceRelease(space);
        if context.is_null() {
            CGImageRelease(thumb);
            return Err(ThumbFailure::Undecodable);
        }
        CGContextDrawImage(
            context,
            CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(width as f64, height as f64),
            ),
            thumb,
        );
        CGContextRelease(context);
        CGImageRelease(thumb);
        let (width, height) = (
            u32::try_from(width).map_err(|_| ThumbFailure::Undecodable)?,
            u32::try_from(height).map_err(|_| ThumbFailure::Undecodable)?,
        );
        image::RgbaImage::from_raw(width, height, pixels).ok_or(ThumbFailure::Undecodable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_reader_never_reads_or_skips_past_the_byte_cap() {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let path = dir.path().join("reader.png");
        std::fs::write(&path, b"0123456789").expect("a file");
        let file = std::fs::File::open(&path).expect("opened");
        let mut reader = SourceReader { file, position: 0 };
        let mut buffer = [0u8; 4];
        assert_eq!(read_some(&mut reader, &mut buffer), 4);
        assert_eq!(&buffer, b"0123");
        assert_eq!(skip_some(&mut reader, 3), 3);
        assert_eq!(read_some(&mut reader, &mut buffer), 3);
        assert_eq!(&buffer[..3], b"789");
        assert_eq!(read_some(&mut reader, &mut buffer), 0);
        assert_eq!(skip_some(&mut reader, -5), 0);
        rewind_to_start(&mut reader);
        assert_eq!(read_some(&mut reader, &mut buffer), 4);
        assert_eq!(&buffer, b"0123");
        reader.position = MAX_SOURCE_BYTES;
        assert_eq!(read_some(&mut reader, &mut buffer), 0);
        assert_eq!(skip_some(&mut reader, 1024), 0);
    }
}
