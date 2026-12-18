use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use ardia_ui::host::ThumbAsk;
use gpui::RenderImage;
use parking_lot::Mutex;

pub const MAX_THUMBNAIL_PIXELS: u32 = 1024;
pub const MAX_DECODES: usize = 2;
pub const KEPT_IMAGES: usize = 256;
pub const KEPT_BYTES: usize = 64 * 1024 * 1024;
pub const RETRY_AFTER: Duration = Duration::from_secs(30);
#[cfg(target_os = "macos")]
pub const MAX_SOURCE_BYTES: u64 = 128 * 1024 * 1024;
#[cfg(not(target_os = "macos"))]
pub const MAX_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_SOURCE_PIXELS: u64 = 64_000_000;
const MAX_WAITING: usize = 64;
pub const KEPT_FAILURES: usize = 1024;
const RECHECK_AFTER: Duration = Duration::from_secs(1);
pub const UNASKED_AFTER: Duration = Duration::from_secs(3);

pub type Notify = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbFailure {
    NotARegularFile,
    NotDownloaded,
    TooLarge,
    Unreadable,
    Undecodable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    device: u64,
    inode: u64,
    size: u64,
    modified: Option<SystemTime>,
}

#[cfg(unix)]
fn identity_of(meta: &std::fs::Metadata) -> Identity {
    use std::os::unix::fs::MetadataExt as _;

    Identity {
        device: meta.dev(),
        inode: meta.ino(),
        size: meta.len(),
        modified: meta.modified().ok(),
    }
}

#[cfg(not(unix))]
fn identity_of(meta: &std::fs::Metadata) -> Identity {
    Identity {
        device: 0,
        inode: 0,
        size: meta.len(),
        modified: meta.modified().ok(),
    }
}

#[cfg(target_os = "macos")]
fn dataless(meta: &std::fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt as _;

    const SF_DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & SF_DATALESS != 0
}

#[cfg(not(target_os = "macos"))]
fn dataless(_: &std::fs::Metadata) -> bool {
    false
}

fn open_without_following(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    options.open(path)
}

fn open_failure(problem: &std::io::Error) -> ThumbFailure {
    if link_loop(problem) {
        ThumbFailure::NotARegularFile
    } else {
        ThumbFailure::Unreadable
    }
}

#[cfg(unix)]
fn link_loop(problem: &std::io::Error) -> bool {
    problem.raw_os_error() == Some(libc::ELOOP)
}

#[cfg(not(unix))]
fn link_loop(_: &std::io::Error) -> bool {
    false
}

fn checked_source(path: &Path) -> Result<(std::fs::Metadata, Identity), ThumbFailure> {
    if !path.is_absolute() {
        return Err(ThumbFailure::NotARegularFile);
    }
    let meta = std::fs::symlink_metadata(path).map_err(|_| ThumbFailure::Unreadable)?;
    if !meta.file_type().is_file() {
        return Err(ThumbFailure::NotARegularFile);
    }
    if dataless(&meta) {
        return Err(ThumbFailure::NotDownloaded);
    }
    if meta.len() == 0 {
        return Err(ThumbFailure::Undecodable);
    }
    if meta.len() > MAX_SOURCE_BYTES {
        return Err(ThumbFailure::TooLarge);
    }
    let identity = identity_of(&meta);
    Ok((meta, identity))
}

fn open_checked(path: &Path) -> Result<(std::fs::File, Identity), ThumbFailure> {
    let (_, seen) = checked_source(path)?;
    let file = open_without_following(path).map_err(|problem| open_failure(&problem))?;
    let opened = file.metadata().map_err(|_| ThumbFailure::Unreadable)?;
    if !opened.file_type().is_file() || dataless(&opened) {
        return Err(ThumbFailure::NotARegularFile);
    }
    let held = identity_of(&opened);
    if (held.device, held.inode) != (seen.device, seen.inode) {
        return Err(ThumbFailure::NotARegularFile);
    }
    if held.size > MAX_SOURCE_BYTES {
        return Err(ThumbFailure::TooLarge);
    }
    Ok((file, held))
}

#[cfg(not(target_os = "macos"))]
fn read_bounded(file: std::fs::File, size: u64) -> Result<Vec<u8>, ThumbFailure> {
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

pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub image: Arc<RenderImage>,
}

impl Thumbnail {
    fn bytes(&self) -> usize {
        (self.width as usize)
            .saturating_mul(self.height as usize)
            .saturating_mul(4)
    }
}

fn within_pixel_budget((width, height): (u64, u64)) -> Result<(), ThumbFailure> {
    match width.checked_mul(height) {
        Some(0) => Err(ThumbFailure::Undecodable),
        Some(area) if area <= MAX_SOURCE_PIXELS => Ok(()),
        _ => Err(ThumbFailure::TooLarge),
    }
}

fn decode_bounded(path: &Path, pixels: u32) -> Result<(Thumbnail, Identity), ThumbFailure> {
    let longest = pixels.clamp(1, MAX_THUMBNAIL_PIXELS);
    let (file, identity) = open_checked(path)?;
    let bgra = decode_bgra(file, identity.size, longest)?;
    let (width, height) = (bgra.width(), bgra.height());
    if width == 0 || height == 0 || width.max(height) > MAX_THUMBNAIL_PIXELS {
        return Err(ThumbFailure::Undecodable);
    }
    let image = Arc::new(RenderImage::new([image::Frame::new(bgra)]));
    Ok((
        Thumbnail {
            width,
            height,
            image,
        },
        identity,
    ))
}

#[cfg(target_os = "macos")]
struct SourceReader {
    file: std::fs::File,
    position: u64,
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct SequentialCallbacks {
    version: u32,
    get_bytes: unsafe extern "C" fn(*mut std::ffi::c_void, *mut std::ffi::c_void, usize) -> usize,
    skip_forward: unsafe extern "C" fn(*mut std::ffi::c_void, i64) -> i64,
    rewind: unsafe extern "C" fn(*mut std::ffi::c_void),
    release_info: unsafe extern "C" fn(*mut std::ffi::c_void),
}

#[cfg(target_os = "macos")]
static SOURCE_CALLBACKS: SequentialCallbacks = SequentialCallbacks {
    version: 0,
    get_bytes: reader_get_bytes,
    skip_forward: reader_skip_forward,
    rewind: reader_rewind,
    release_info: reader_release,
};

#[cfg(target_os = "macos")]
fn read_some(reader: &mut SourceReader, buffer: &mut [u8]) -> usize {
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

#[cfg(target_os = "macos")]
fn skip_some(reader: &mut SourceReader, count: i64) -> i64 {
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

#[cfg(target_os = "macos")]
fn rewind_to_start(reader: &mut SourceReader) {
    use std::io::Seek as _;

    if reader.file.seek(std::io::SeekFrom::Start(0)).is_ok() {
        reader.position = 0;
    }
}

#[cfg(target_os = "macos")]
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

#[cfg(target_os = "macos")]
unsafe extern "C" fn reader_skip_forward(info: *mut std::ffi::c_void, count: i64) -> i64 {
    if info.is_null() {
        return 0;
    }
    skip_some(unsafe { &mut *info.cast::<SourceReader>() }, count)
}

#[cfg(target_os = "macos")]
unsafe extern "C" fn reader_rewind(info: *mut std::ffi::c_void) {
    if !info.is_null() {
        rewind_to_start(unsafe { &mut *info.cast::<SourceReader>() });
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" fn reader_release(info: *mut std::ffi::c_void) {
    if !info.is_null() {
        drop(unsafe { Box::from_raw(info.cast::<SourceReader>()) });
    }
}

#[cfg(target_os = "macos")]
fn decode_bgra(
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

#[cfg(not(target_os = "macos"))]
fn decode_bgra(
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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    path: PathBuf,
    pixels: u32,
}

enum Slot {
    Waiting {
        generation: u64,
        asked: Instant,
    },
    Ready {
        image: Arc<RenderImage>,
        bytes: usize,
        identity: Identity,
        checked: Instant,
        used: u64,
    },
    Failed {
        at: Instant,
    },
    Unsupported {
        at: Instant,
    },
}

impl Slot {
    fn ready(&self) -> bool {
        matches!(self, Slot::Ready { .. })
    }

    fn failed_at(&self) -> Option<Instant> {
        match self {
            Slot::Failed { at } | Slot::Unsupported { at } => Some(*at),
            _ => None,
        }
    }
}

struct Entry {
    slot: Slot,
    ephemeral: bool,
}

struct Job {
    key: Key,
    generation: u64,
}

type Sizes = HashMap<u32, Entry>;

#[derive(Default)]
struct Shelf {
    files: HashMap<PathBuf, Sizes>,
    waiting: VecDeque<Job>,
    decoding: usize,
    generation: u64,
    uses: u64,
    kept_bytes: usize,
    notify: Option<Notify>,
}

impl Shelf {
    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    fn touch(&mut self) -> u64 {
        self.uses += 1;
        self.uses
    }

    fn entry(&self, path: &Path, pixels: u32) -> Option<&Entry> {
        self.files.get(path)?.get(&pixels)
    }

    fn entry_mut(&mut self, path: &Path, pixels: u32) -> Option<&mut Entry> {
        self.files.get_mut(path)?.get_mut(&pixels)
    }

    fn entries(&self) -> impl Iterator<Item = (&PathBuf, u32, &Entry)> {
        self.files.iter().flat_map(|(path, sizes)| {
            sizes
                .iter()
                .map(move |(pixels, entry)| (path, *pixels, entry))
        })
    }

    fn insert(&mut self, key: Key, entry: Entry) {
        self.remove(&key.path, key.pixels);
        self.files
            .entry(key.path)
            .or_default()
            .insert(key.pixels, entry);
    }

    fn remove(&mut self, path: &Path, pixels: u32) {
        let Some(sizes) = self.files.get_mut(path) else {
            return;
        };
        if let Some(Entry {
            slot: Slot::Ready { bytes, .. },
            ..
        }) = sizes.remove(&pixels)
        {
            self.kept_bytes = self.kept_bytes.saturating_sub(bytes);
        }
        if sizes.is_empty() {
            self.files.remove(path);
        }
    }

    fn remove_file(&mut self, path: &Path) {
        if let Some(sizes) = self.files.remove(path) {
            let freed: usize = sizes
                .values()
                .filter_map(|entry| match entry.slot {
                    Slot::Ready { bytes, .. } => Some(bytes),
                    _ => None,
                })
                .sum();
            self.kept_bytes = self.kept_bytes.saturating_sub(freed);
        }
    }

    fn larger_ready(&mut self, path: &Path, pixels: u32) -> Option<Arc<RenderImage>> {
        let used = self.uses + 1;
        let sizes = self.files.get_mut(path)?;
        let (_, entry) = sizes
            .iter_mut()
            .filter(|(other, entry)| **other > pixels && entry.slot.ready())
            .min_by_key(|(other, _)| **other)?;
        let Slot::Ready {
            image, used: last, ..
        } = &mut entry.slot
        else {
            return None;
        };
        *last = used;
        let image = Arc::clone(image);
        self.uses = used;
        Some(image)
    }

    fn ready_count(&self) -> usize {
        self.entries()
            .filter(|(_, _, entry)| entry.slot.ready())
            .count()
    }

    fn trim(&mut self) {
        while self.ready_count() > KEPT_IMAGES || self.kept_bytes > KEPT_BYTES {
            let oldest = self
                .entries()
                .filter_map(|(path, pixels, entry)| match entry.slot {
                    Slot::Ready { used, .. } => Some((used, path.clone(), pixels)),
                    _ => None,
                })
                .min_by_key(|(used, _, _)| *used);
            match oldest {
                Some((_, path, pixels)) => self.remove(&path, pixels),
                None => return,
            }
        }
        self.forget_old_failures();
    }

    fn failed_count(&self) -> usize {
        self.entries()
            .filter(|(_, _, entry)| entry.slot.failed_at().is_some())
            .count()
    }

    fn forget_old_failures(&mut self) {
        if self.failed_count() <= KEPT_FAILURES {
            return;
        }
        let now = Instant::now();
        for sizes in self.files.values_mut() {
            sizes.retain(|_, entry| {
                entry
                    .slot
                    .failed_at()
                    .is_none_or(|at| now.saturating_duration_since(at) < RETRY_AFTER)
            });
        }
        self.files.retain(|_, sizes| !sizes.is_empty());
        let mut failures: Vec<(Instant, PathBuf, u32)> = self
            .entries()
            .filter_map(|(path, pixels, entry)| {
                entry.slot.failed_at().map(|at| (at, path.clone(), pixels))
            })
            .collect();
        let excess = failures.len().saturating_sub(KEPT_FAILURES);
        if excess == 0 {
            return;
        }
        failures.select_nth_unstable_by_key(excess - 1, |(at, _, _)| *at);
        for (_, path, pixels) in failures.into_iter().take(excess) {
            self.remove(&path, pixels);
        }
    }

    fn refuse(&mut self, key: Key, ephemeral: bool, now: Instant) {
        self.insert(
            key,
            Entry {
                slot: Slot::Unsupported { at: now },
                ephemeral,
            },
        );
        self.forget_old_failures();
    }

    fn queue(&mut self, key: Key, ephemeral: bool, now: Instant) -> bool {
        let generation = self.next_generation();
        self.insert(
            key.clone(),
            Entry {
                slot: Slot::Waiting {
                    generation,
                    asked: now,
                },
                ephemeral,
            },
        );
        self.waiting.push_back(Job { key, generation });
        while self.waiting.len() > MAX_WAITING {
            if let Some(old) = self.waiting.pop_front()
                && self.waits_for(&old)
            {
                self.remove(&old.key.path, old.key.pixels);
            }
        }
        if self.decoding < MAX_DECODES {
            self.decoding += 1;
            return true;
        }
        false
    }

    fn take_job(&mut self, now: Instant) -> Option<Job> {
        while let Some(job) = self.waiting.pop_front() {
            match self
                .entry(&job.key.path, job.key.pixels)
                .map(|entry| &entry.slot)
            {
                Some(Slot::Waiting { generation, asked }) if *generation == job.generation => {
                    if now.saturating_duration_since(*asked) < UNASKED_AFTER {
                        return Some(job);
                    }
                    self.remove(&job.key.path, job.key.pixels);
                }
                _ => {}
            }
        }
        self.decoding = self.decoding.saturating_sub(1);
        None
    }

    fn waits_for(&self, job: &Job) -> bool {
        matches!(
            self.entry(&job.key.path, job.key.pixels).map(|entry| &entry.slot),
            Some(Slot::Waiting { generation, .. }) if *generation == job.generation
        )
    }

    fn landed(&mut self, job: &Job, result: Result<(Thumbnail, Identity), ThumbFailure>) -> bool {
        if !self.waits_for(job) {
            return false;
        }
        let ephemeral = self
            .entry(&job.key.path, job.key.pixels)
            .is_some_and(|entry| entry.ephemeral);
        let slot = match result {
            Ok((thumbnail, identity)) => {
                let bytes = thumbnail.bytes();
                self.kept_bytes = self.kept_bytes.saturating_add(bytes);
                Slot::Ready {
                    image: thumbnail.image,
                    bytes,
                    identity,
                    checked: Instant::now(),
                    used: self.touch(),
                }
            }
            Err(_) => Slot::Failed { at: Instant::now() },
        };
        if let Some(entry) = self.entry_mut(&job.key.path, job.key.pixels) {
            *entry = Entry { slot, ephemeral };
        }
        self.trim();
        true
    }
}

type Decoder = Arc<dyn Fn(&Path, u32) -> Result<(Thumbnail, Identity), ThumbFailure> + Send + Sync>;

#[derive(Clone)]
pub struct FileThumbnails {
    shelf: Arc<Mutex<Shelf>>,
    decode: Decoder,
}

impl Default for FileThumbnails {
    fn default() -> FileThumbnails {
        FileThumbnails::new()
    }
}

enum Look {
    Answer(ThumbAsk),
    Recheck(Identity),
    Queue,
}

pub fn has_picture_name(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        crate::folder_media::media_kind_of_name(name) == Some(ardia_ui::host::FileMediaKind::Image)
    })
}

impl FileThumbnails {
    pub fn new() -> FileThumbnails {
        FileThumbnails::with_decoder(Arc::new(decode_bounded))
    }

    fn with_decoder(decode: Decoder) -> FileThumbnails {
        FileThumbnails {
            shelf: Arc::new(Mutex::new(Shelf::default())),
            decode,
        }
    }

    pub fn shared() -> &'static FileThumbnails {
        static SHARED: OnceLock<FileThumbnails> = OnceLock::new();
        SHARED.get_or_init(FileThumbnails::new)
    }

    fn look(&self, path: &Path, pixels: u32, now: Instant) -> Look {
        let mut shelf = self.shelf.lock();
        let uses = shelf.uses + 1;
        match shelf.entry_mut(path, pixels).map(|entry| &mut entry.slot) {
            Some(Slot::Ready {
                image,
                identity,
                checked,
                used,
                ..
            }) => {
                if now.saturating_duration_since(*checked) >= RECHECK_AFTER {
                    return Look::Recheck(*identity);
                }
                *used = uses;
                let image = Arc::clone(image);
                shelf.uses = uses;
                Look::Answer(ThumbAsk::Ready(image))
            }
            Some(Slot::Waiting { asked, .. }) => {
                *asked = now;
                Look::Answer(
                    shelf
                        .larger_ready(path, pixels)
                        .map_or(ThumbAsk::Pending, ThumbAsk::Ready),
                )
            }
            Some(Slot::Unsupported { at }) if now.saturating_duration_since(*at) < RETRY_AFTER => {
                Look::Answer(ThumbAsk::Unsupported)
            }
            Some(Slot::Failed { at }) if now.saturating_duration_since(*at) < RETRY_AFTER => {
                Look::Answer(ThumbAsk::Failed)
            }
            _ => match shelf.larger_ready(path, pixels) {
                Some(image) => Look::Answer(ThumbAsk::Ready(image)),
                None => Look::Queue,
            },
        }
    }

    pub fn ask(
        &self,
        path: &Path,
        pixels: u32,
        ephemeral: bool,
        notify: impl FnOnce() -> Notify,
    ) -> ThumbAsk {
        if pixels == 0 || !path.is_absolute() {
            return ThumbAsk::Failed;
        }
        let pixels = pixels.min(MAX_THUMBNAIL_PIXELS);
        let now = Instant::now();
        match self.look(path, pixels, now) {
            Look::Answer(answer) => return answer,
            Look::Recheck(identity) => {
                let same = std::fs::symlink_metadata(path)
                    .is_ok_and(|meta| meta.file_type().is_file() && identity_of(&meta) == identity);
                let mut shelf = self.shelf.lock();
                if same {
                    let uses = shelf.touch();
                    if let Some(Entry {
                        slot:
                            Slot::Ready {
                                image,
                                checked,
                                used,
                                ..
                            },
                        ..
                    }) = shelf.entry_mut(path, pixels)
                    {
                        *checked = now;
                        *used = uses;
                        return ThumbAsk::Ready(Arc::clone(image));
                    }
                } else {
                    shelf.remove(path, pixels);
                }
            }
            Look::Queue => {}
        }
        let key = Key {
            path: path.to_path_buf(),
            pixels,
        };
        if !has_picture_name(path) {
            self.shelf.lock().refuse(key, ephemeral, now);
            return ThumbAsk::Unsupported;
        }
        let start = {
            let mut shelf = self.shelf.lock();
            if shelf.notify.is_none() {
                shelf.notify = Some(notify());
            }
            shelf.queue(key, ephemeral, now)
        };
        if start {
            self.start_decoding();
        }
        ThumbAsk::Pending
    }

    fn start_decoding(&self) {
        let me = self.clone();
        let started = crate::counted::thread_under(
            "ardia-file-thumbnail",
            crate::counted::token(),
            move || me.decode_waiting(),
        );
        if let Err(problem) = started {
            log::debug!("file thumbnails couldn't be drawn: {problem}");
            let mut shelf = self.shelf.lock();
            shelf.decoding = shelf.decoding.saturating_sub(1);
        }
    }

    fn decode_waiting(&self) {
        loop {
            let Some(job) = self.shelf.lock().take_job(Instant::now()) else {
                return;
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                (self.decode)(&job.key.path, job.key.pixels)
            }))
            .unwrap_or(Err(ThumbFailure::Undecodable));
            let failed = result.is_err();
            let (landed, notify) = {
                let mut shelf = self.shelf.lock();
                (shelf.landed(&job, result), shelf.notify.clone())
            };
            if landed && failed {
                ardia_telemetry::counts::add("library_thumbnail_failures", 1);
            }
            if landed && let Some(notify) = notify {
                notify();
            }
        }
    }

    pub fn forget(&self, paths: Option<&[PathBuf]>) {
        let mut shelf = self.shelf.lock();
        shelf.generation += 1;
        match paths {
            None => {
                shelf.files.clear();
                shelf.waiting.clear();
                shelf.kept_bytes = 0;
            }
            Some(paths) => {
                for path in paths {
                    shelf.remove_file(path);
                }
            }
        }
    }

    pub fn forget_ephemeral(&self) {
        let mut shelf = self.shelf.lock();
        shelf.generation += 1;
        let gone: Vec<(PathBuf, u32)> = shelf
            .entries()
            .filter(|(_, _, entry)| entry.ephemeral)
            .map(|(path, pixels, _)| (path.clone(), pixels))
            .collect();
        for (path, pixels) in gone {
            shelf.remove(&path, pixels);
        }
    }

    pub fn kept(&self) -> (usize, usize) {
        let shelf = self.shelf.lock();
        (shelf.ready_count(), shelf.kept_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    fn scratch() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("ardia-thumbnails-")
            .tempdir()
            .expect("a scratch folder under TMPDIR")
    }

    fn quiet() -> Notify {
        Arc::new(|| {})
    }

    fn settle_until(done: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        done()
    }

    fn png_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
        out.extend_from_slice(&u32::try_from(data.len()).expect("chunk size").to_be_bytes());
        out.extend_from_slice(&kind);
        out.extend_from_slice(data);
        let mut crc = flate2::Crc::new();
        crc.update(&kind);
        crc.update(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
    }

    fn blank_png(side: u32) -> Vec<u8> {
        use std::io::Write as _;

        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::new();
        header.extend_from_slice(&side.to_be_bytes());
        header.extend_from_slice(&side.to_be_bytes());
        header.extend_from_slice(&[1, 0, 0, 0, 0]);
        png_chunk(&mut out, *b"IHDR", &header);
        let row = vec![0u8; 1 + side.div_ceil(8) as usize];
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        for _ in 0..side {
            packed.write_all(&row).expect("compressed row");
        }
        png_chunk(
            &mut out,
            *b"IDAT",
            &packed.finish().expect("compressed image"),
        );
        png_chunk(&mut out, *b"IEND", &[]);
        out
    }

    fn fake(side: u32) -> Thumbnail {
        Thumbnail {
            width: side,
            height: side,
            image: Arc::new(RenderImage::new([image::Frame::new(
                image::RgbaImage::new(1, 1),
            )])),
        }
    }

    fn fake_identity() -> Identity {
        Identity {
            device: 0,
            inode: 0,
            size: 1,
            modified: None,
        }
    }

    #[test]
    fn a_large_picture_gives_a_small_thumbnail() {
        let dir = scratch();
        let path = dir.path().join("large.png");
        std::fs::write(&path, blank_png(8_000)).expect("a large picture");
        let started = Instant::now();
        let (thumbnail, _) = decode_bounded(&path, 4096).expect("a thumbnail");
        assert!(thumbnail.width.max(thumbnail.height) <= MAX_THUMBNAIL_PIXELS);
        assert_eq!(thumbnail.width, MAX_THUMBNAIL_PIXELS);
        let (small, _) = decode_bounded(&path, 256).expect("a small thumbnail");
        assert_eq!((small.width, small.height), (256, 256));
        assert!(started.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn a_small_file_that_claims_too_many_pixels_is_never_decoded() {
        let dir = scratch();
        let path = dir.path().join("bomb.png");
        let bomb = blank_png(20_000);
        assert!(bomb.len() < 1024 * 1024, "{} bytes", bomb.len());
        std::fs::write(&path, bomb).expect("a picture that claims 400 million pixels");
        assert!(matches!(
            decode_bounded(&path, 256),
            Err(ThumbFailure::TooLarge)
        ));
    }

    #[test]
    fn the_pixel_budget_refuses_empty_huge_and_overflowing_sizes() {
        assert_eq!(within_pixel_budget((8_000, 8_000)), Ok(()));
        assert_eq!(
            within_pixel_budget((8_000, 8_001)),
            Err(ThumbFailure::TooLarge)
        );
        assert_eq!(
            within_pixel_budget((u64::MAX, 2)),
            Err(ThumbFailure::TooLarge)
        );
        assert_eq!(
            within_pixel_budget((0, 512)),
            Err(ThumbFailure::Undecodable)
        );
    }

    #[test]
    fn a_corrupt_picture_fails_and_is_not_retried_soon() {
        let dir = scratch();
        let path = dir.path().join("broken.png");
        let mut truncated = blank_png(64);
        truncated.truncate(truncated.len() / 2);
        std::fs::write(&path, truncated).expect("a broken picture");
        let tries = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&tries);
        let thumbnails = FileThumbnails::with_decoder(Arc::new(move |path, pixels| {
            counted.fetch_add(1, Ordering::SeqCst);
            decode_bounded(path, pixels)
        }));
        assert!(matches!(
            thumbnails.ask(&path, 128, false, quiet),
            ThumbAsk::Pending
        ));
        assert!(settle_until(|| matches!(
            thumbnails.ask(&path, 128, false, quiet),
            ThumbAsk::Failed
        )));
        for _ in 0..5 {
            assert!(matches!(
                thumbnails.ask(&path, 128, false, quiet),
                ThumbAsk::Failed
            ));
        }
        assert_eq!(tries.load(Ordering::SeqCst), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_or_special_file_is_refused() {
        let dir = scratch();
        let real = dir.path().join("real.png");
        std::fs::write(&real, blank_png(16)).expect("a picture");
        let link = dir.path().join("link.png");
        std::os::unix::fs::symlink(&real, &link).expect("a symlink");
        assert!(matches!(
            decode_bounded(&link, 64),
            Err(ThumbFailure::NotARegularFile)
        ));
        assert!(matches!(
            decode_bounded(dir.path(), 64),
            Err(ThumbFailure::NotARegularFile)
        ));
        assert!(matches!(
            decode_bounded(Path::new("relative.png"), 64),
            Err(ThumbFailure::NotARegularFile)
        ));
        assert!(decode_bounded(&real, 64).is_ok());
    }

    #[test]
    fn a_private_thumbnail_stays_in_memory_and_goes_when_the_session_ends() {
        let dir = scratch();
        let path = dir.path().join("private.png");
        std::fs::write(&path, blank_png(32)).expect("a picture");
        let thumbnails = FileThumbnails::new();
        assert!(matches!(
            thumbnails.ask(&path, 32, true, quiet),
            ThumbAsk::Pending
        ));
        assert!(settle_until(|| matches!(
            thumbnails.ask(&path, 32, true, quiet),
            ThumbAsk::Ready(_)
        )));
        let beside: Vec<_> = std::fs::read_dir(dir.path())
            .expect("the folder")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        assert_eq!(beside, [std::ffi::OsString::from("private.png")]);
        assert_eq!(thumbnails.kept().0, 1);
        thumbnails.forget_ephemeral();
        assert_eq!(thumbnails.kept(), (0, 0));
    }

    #[test]
    fn a_forget_during_a_decode_drops_the_late_result() {
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let thumbnails = FileThumbnails::with_decoder(Arc::new(move |_, side| {
            let _ = held.lock().recv();
            Ok((fake(side), fake_identity()))
        }));
        let path = Path::new("/nowhere/late.png");
        assert!(matches!(
            thumbnails.ask(path, 64, false, quiet),
            ThumbAsk::Pending
        ));
        thumbnails.forget(None);
        release.send(()).expect("released");
        assert!(settle_until(|| thumbnails.shelf.lock().decoding == 0));
        assert_eq!(thumbnails.kept(), (0, 0));
    }

    #[test]
    fn at_most_two_decodes_run_at_once() {
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let (now, peak) = (Arc::clone(&running), Arc::clone(&most));
        let thumbnails = FileThumbnails::with_decoder(Arc::new(move |_, side| {
            let at = now.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(at, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(15));
            now.fetch_sub(1, Ordering::SeqCst);
            Ok((fake(side), fake_identity()))
        }));
        for index in 0..12 {
            thumbnails.ask(Path::new(&format!("/nowhere/{index}.png")), 8, false, quiet);
        }
        assert!(settle_until(|| thumbnails.kept().0 == 12));
        assert!(most.load(Ordering::SeqCst) <= MAX_DECODES);
    }

    #[test]
    fn the_cache_keeps_at_most_its_count_and_bytes() {
        let thumbnails =
            FileThumbnails::with_decoder(Arc::new(|_, side| Ok((fake(side), fake_identity()))));
        for index in 0..(KEPT_IMAGES + 40) {
            let path = PathBuf::from(format!("/nowhere/{index}.png"));
            thumbnails.ask(&path, 8, false, quiet);
            assert!(settle_until(|| !matches!(
                thumbnails.ask(&path, 8, false, quiet),
                ThumbAsk::Pending
            )));
        }
        assert_eq!(thumbnails.kept().0, KEPT_IMAGES);
        for index in 0..8 {
            let path = PathBuf::from(format!("/nowhere/big-{index}.png"));
            thumbnails.ask(&path, MAX_THUMBNAIL_PIXELS, false, quiet);
            assert!(settle_until(|| !matches!(
                thumbnails.ask(&path, MAX_THUMBNAIL_PIXELS, false, quiet),
                ThumbAsk::Pending
            )));
        }
        let (_, bytes) = thumbnails.kept();
        assert!(bytes <= KEPT_BYTES, "{bytes} bytes kept");
    }

    #[test]
    fn a_decoder_that_panics_fails_that_file_and_keeps_decoding_others() {
        let thumbnails = FileThumbnails::with_decoder(Arc::new(|path, side| {
            if path.ends_with("panics.png") {
                panic!("a decoder broke");
            }
            Ok((fake(side), fake_identity()))
        }));
        for _ in 0..MAX_DECODES + 1 {
            let path = Path::new("/nowhere/panics.png");
            thumbnails.forget(Some(&[path.to_path_buf()]));
            thumbnails.ask(path, 8, false, quiet);
            assert!(settle_until(|| matches!(
                thumbnails.ask(path, 8, false, quiet),
                ThumbAsk::Failed
            )));
        }
        let fine = Path::new("/nowhere/fine.png");
        thumbnails.ask(fine, 8, false, quiet);
        assert!(settle_until(|| matches!(
            thumbnails.ask(fine, 8, false, quiet),
            ThumbAsk::Ready(_)
        )));
        assert!(settle_until(|| thumbnails.shelf.lock().decoding == 0));
    }

    #[test]
    fn failed_files_are_remembered_only_up_to_a_bound() {
        let mut shelf = Shelf::default();
        let key_of = |index: usize| Key {
            path: PathBuf::from(format!("/nowhere/{index}.png")),
            pixels: 8,
        };
        for index in 0..(KEPT_FAILURES + 50) {
            shelf.queue(key_of(index), false, Instant::now());
            let job = shelf.take_job(Instant::now()).expect("the job just queued");
            assert!(shelf.landed(&job, Err(ThumbFailure::Undecodable)));
        }
        assert_eq!(shelf.failed_count(), KEPT_FAILURES);
        let first = key_of(0);
        assert!(shelf.entry(&first.path, first.pixels).is_none());
        let last = key_of(KEPT_FAILURES + 49);
        assert!(matches!(
            shelf
                .entry(&last.path, last.pixels)
                .map(|entry| &entry.slot),
            Some(Slot::Failed { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_picture_that_cannot_be_opened_is_unreadable() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = scratch();
        let path = dir.path().join("locked.png");
        std::fs::write(&path, blank_png(16)).expect("a picture");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).expect("chmod 000");
        let result = decode_bounded(&path, 64).map(|_| ());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .expect("chmod back");
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        assert_eq!(result, Err(ThumbFailure::Unreadable));
    }

    #[test]
    fn a_file_that_is_not_a_picture_is_never_read() {
        let tries = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&tries);
        let thumbnails = FileThumbnails::with_decoder(Arc::new(move |_, side| {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok((fake(side), fake_identity()))
        }));
        for name in [
            "clip.mov",
            "song.mp3",
            "setup.dmg",
            "noextension",
            ".hidden.png",
        ] {
            let path = PathBuf::from("/nowhere").join(name);
            for _ in 0..3 {
                assert!(matches!(
                    thumbnails.ask(&path, 64, false, quiet),
                    ThumbAsk::Unsupported
                ));
            }
        }
        assert_eq!(tries.load(Ordering::SeqCst), 0);
        assert_eq!(thumbnails.kept(), (0, 0));
        assert_eq!(thumbnails.shelf.lock().decoding, 0);
    }

    #[test]
    fn a_file_over_the_byte_cap_is_refused_before_it_is_read() {
        let dir = scratch();
        let path = dir.path().join("huge.png");
        let file = std::fs::File::create(&path).expect("a file");
        file.set_len(MAX_SOURCE_BYTES + 1).expect("a sparse file");
        assert!(matches!(
            decode_bounded(&path, 64),
            Err(ThumbFailure::TooLarge)
        ));
        std::fs::write(&path, b"").expect("emptied");
        assert!(matches!(
            decode_bounded(&path, 64),
            Err(ThumbFailure::Undecodable)
        ));
    }

    #[test]
    fn a_queued_thumbnail_no_one_asks_for_again_is_dropped_unread() {
        let mut shelf = Shelf::default();
        let started = Instant::now();
        let key = |name: &str| Key {
            path: PathBuf::from("/nowhere").join(name),
            pixels: 8,
        };
        assert!(shelf.queue(key("kept.png"), false, started));
        assert!(shelf.queue(key("left.png"), false, started));
        assert!(!shelf.queue(key("wanted.png"), false, started));
        let later = started + UNASKED_AFTER;
        if let Some(Entry {
            slot: Slot::Waiting { asked, .. },
            ..
        }) = shelf.entry_mut(Path::new("/nowhere/wanted.png"), 8)
        {
            *asked = later;
        }
        let job = shelf.take_job(later).expect("the job asked for again");
        assert_eq!(job.key, key("wanted.png"));
        assert!(shelf.entry(Path::new("/nowhere/kept.png"), 8).is_none());
        assert!(shelf.entry(Path::new("/nowhere/left.png"), 8).is_none());
        assert!(shelf.take_job(later).is_none());
        assert_eq!(shelf.decoding, 1);
        assert!(shelf.take_job(later).is_none());
        assert_eq!(shelf.decoding, 0);
    }

    #[test]
    fn closing_the_library_drops_the_queue_and_its_threads_end() {
        let tries = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&tries);
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let thumbnails = FileThumbnails::with_decoder(Arc::new(move |_, side| {
            counted.fetch_add(1, Ordering::SeqCst);
            let _ = held.lock().recv();
            Ok((fake(side), fake_identity()))
        }));
        for index in 0..40 {
            thumbnails.ask(
                Path::new(&format!("/nowhere/queued-{index}.png")),
                8,
                false,
                quiet,
            );
        }
        thumbnails.forget(None);
        drop(release);
        assert!(settle_until(|| thumbnails.shelf.lock().decoding == 0));
        assert!(tries.load(Ordering::SeqCst) <= MAX_DECODES);
        assert_eq!(thumbnails.kept(), (0, 0));
        assert!(settle_until(|| Arc::strong_count(&thumbnails.shelf) == 1));
    }

    #[test]
    fn the_notice_is_made_once_not_on_every_ask() {
        let thumbnails =
            FileThumbnails::with_decoder(Arc::new(|_, side| Ok((fake(side), fake_identity()))));
        let made = Arc::new(AtomicUsize::new(0));
        for index in 0..6 {
            let made = Arc::clone(&made);
            thumbnails.ask(
                Path::new(&format!("/nowhere/notice-{index}.png")),
                8,
                false,
                move || {
                    made.fetch_add(1, Ordering::SeqCst);
                    quiet()
                },
            );
        }
        assert_eq!(made.load(Ordering::SeqCst), 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_source_reader_never_reads_or_skips_past_the_byte_cap() {
        let dir = scratch();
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

    #[test]
    fn a_file_that_only_claims_to_be_a_picture_fails_cleanly() {
        let dir = scratch();
        let path = dir.path().join("fake.png");
        std::fs::write(&path, b"<html>not a picture</html>").expect("a file");
        assert!(matches!(
            decode_bounded(&path, 64),
            Err(ThumbFailure::Undecodable)
        ));
        let header_only = dir.path().join("header.png");
        let mut png = blank_png(64);
        png.truncate(33);
        std::fs::write(&header_only, png).expect("a header with no pixels");
        assert!(decode_bounded(&header_only, 64).is_err());
    }

    #[test]
    fn a_larger_thumbnail_of_the_same_file_stands_in() {
        let thumbnails =
            FileThumbnails::with_decoder(Arc::new(|_, side| Ok((fake(side), fake_identity()))));
        let path = Path::new("/nowhere/shared.png");
        thumbnails.ask(path, 512, false, quiet);
        assert!(settle_until(|| thumbnails.kept().0 == 1));
        assert!(matches!(
            thumbnails.ask(path, 128, false, quiet),
            ThumbAsk::Ready(_)
        ));
        assert!(matches!(
            thumbnails.ask(path, 0, false, quiet),
            ThumbAsk::Failed
        ));
    }
}
