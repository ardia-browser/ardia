use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ardia_ui::host::{
    FOLDER_MEDIA_LIMIT, FileMediaKind, FolderFile, FolderListing, FolderStatus, FolderWatchToken,
};
use parking_lot::Mutex;

use crate::folder_watch::FolderWatcher;

pub const SCAN_CAP: usize = 20_000;
pub const SETTLE: Duration = Duration::from_millis(250);
pub const LONGEST_WAIT: Duration = Duration::from_secs(1);
const KEPT_FOLDERS: usize = 8;
const LONGEST_MEDIA_EXTENSION: usize = 8;
pub const MAX_WATCHES: usize = 64;

pub type Notify = Arc<dyn Fn() + Send + Sync>;

const IMAGE_EXTENSIONS: [&str; 14] = [
    "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff", "svg",
    "ico", "jxl",
];
const VIDEO_EXTENSIONS: [&str; 12] = [
    "mp4", "m4v", "mov", "webm", "mkv", "avi", "wmv", "mpg", "mpeg", "3gp", "ogv", "flv",
];
const AUDIO_EXTENSIONS: [&str; 15] = [
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "aif", "aiff", "wma", "mid", "midi",
    "caf", "alac",
];

pub fn kind_from_table(extension: &str) -> Option<FileMediaKind> {
    let lower = extension.to_ascii_lowercase();
    let lower = lower.as_str();
    if IMAGE_EXTENSIONS.contains(&lower) {
        Some(FileMediaKind::Image)
    } else if VIDEO_EXTENSIONS.contains(&lower) {
        Some(FileMediaKind::Video)
    } else if AUDIO_EXTENSIONS.contains(&lower) {
        Some(FileMediaKind::Audio)
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
fn kind_by_content_type(extension: &str) -> Option<FileMediaKind> {
    use objc2_foundation::NSString;
    use objc2_uniform_type_identifiers::UTType;

    objc2::rc::autoreleasepool(|_| {
        let kind = UTType::typeWithFilenameExtension(&NSString::from_str(extension))?;
        let conforms = |identifier: &str| {
            UTType::typeWithIdentifier(&NSString::from_str(identifier))
                .is_some_and(|wanted| kind.conformsToType(&wanted))
        };
        if conforms("public.image") {
            Some(FileMediaKind::Image)
        } else if conforms("public.movie") {
            Some(FileMediaKind::Video)
        } else if conforms("public.audio") {
            Some(FileMediaKind::Audio)
        } else {
            None
        }
    })
}

#[cfg(not(target_os = "macos"))]
fn kind_by_content_type(extension: &str) -> Option<FileMediaKind> {
    kind_from_table(extension)
}

#[derive(Default)]
struct KindBook {
    known: HashMap<String, Option<FileMediaKind>>,
}

impl KindBook {
    fn kind_of(&mut self, name: &OsStr) -> Option<FileMediaKind> {
        let extension = Path::new(name).extension()?.to_str()?;
        if extension.is_empty() || extension.len() > LONGEST_MEDIA_EXTENSION {
            return None;
        }
        let extension = extension.to_ascii_lowercase();
        if let Some(known) = self.known.get(&extension) {
            return *known;
        }
        let kind = kind_by_content_type(&extension);
        self.known.insert(extension, kind);
        kind
    }
}

pub fn media_kind_of_name(name: &OsStr) -> Option<FileMediaKind> {
    if hidden(name) {
        return None;
    }
    KindBook::default().kind_of(name)
}

pub fn shown_name(name: &OsStr) -> String {
    name.to_string_lossy()
        .chars()
        .filter(|c| !hides_text(*c))
        .collect()
}

fn hides_text(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
        )
}

fn hidden(name: &OsStr) -> bool {
    name.as_encoded_bytes().first() == Some(&b'.')
}

fn millis(at: SystemTime) -> i64 {
    match at.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_millis()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

#[cfg(target_os = "macos")]
fn added_to_folder_ms(path: &Path) -> Option<i64> {
    use std::os::unix::ffi::OsStrExt as _;

    #[repr(C, packed(4))]
    struct AddedReply {
        length: u32,
        returned: libc::attribute_set_t,
        added: libc::timespec,
    }

    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut asked = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS | libc::ATTR_CMN_ADDEDTIME,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut reply = std::mem::MaybeUninit::<AddedReply>::zeroed();
    let answered = unsafe {
        libc::getattrlist(
            c_path.as_ptr(),
            (&raw mut asked).cast(),
            reply.as_mut_ptr().cast(),
            std::mem::size_of::<AddedReply>(),
            libc::FSOPT_NOFOLLOW,
        )
    };
    if answered != 0 {
        return None;
    }
    let reply = unsafe { reply.assume_init() };
    let returned = reply.returned.commonattr;
    if returned & libc::ATTR_CMN_ADDEDTIME == 0 {
        return None;
    }
    let added = reply.added;
    let seconds = added.tv_sec;
    let nanos = added.tv_nsec;
    Some(
        seconds
            .saturating_mul(1000)
            .saturating_add(nanos / 1_000_000),
    )
}

#[cfg(not(target_os = "macos"))]
fn added_to_folder_ms(_: &Path) -> Option<i64> {
    None
}

fn file_from(
    path: PathBuf,
    name: &OsStr,
    meta: &std::fs::Metadata,
    kind: FileMediaKind,
) -> FolderFile {
    let modified_ms = meta.modified().map(millis).ok();
    let created_ms = meta.created().map(millis).ok();
    let modified = modified_ms.or(created_ms).unwrap_or(0);
    let added_ms = added_to_folder_ms(&path).or(created_ms).unwrap_or(modified);
    FolderFile {
        name: shown_name(name),
        path,
        size: meta.len(),
        added_ms,
        modified_ms: modified,
        kind,
    }
}

struct Ranked {
    order: usize,
    file: FolderFile,
}

impl Ranked {
    fn rank(&self) -> (i64, std::cmp::Reverse<usize>) {
        (self.file.added_ms, std::cmp::Reverse(self.order))
    }
}

impl PartialEq for Ranked {
    fn eq(&self, other: &Self) -> bool {
        self.rank() == other.rank()
    }
}

impl Eq for Ranked {}

impl PartialOrd for Ranked {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Ranked {
    fn cmp(&self, other: &Self) -> Ordering {
        other.rank().cmp(&self.rank())
    }
}

struct Newest {
    limit: usize,
    kept: BinaryHeap<Ranked>,
}

impl Newest {
    fn new(limit: usize) -> Newest {
        Newest {
            limit,
            kept: BinaryHeap::with_capacity(limit.min(1024) + 1),
        }
    }

    fn offer(&mut self, ranked: Ranked) {
        if self.kept.len() < self.limit {
            self.kept.push(ranked);
            return;
        }
        if let Some(oldest) = self.kept.peek()
            && ranked.rank() > oldest.rank()
        {
            self.kept.pop();
            self.kept.push(ranked);
        }
    }

    fn newest_first(self) -> Vec<FolderFile> {
        self.kept
            .into_sorted_vec()
            .into_iter()
            .map(|ranked| ranked.file)
            .collect()
    }
}

pub fn volume_missing(folder: &Path) -> bool {
    let mut parts = folder.components().filter_map(|part| match part {
        std::path::Component::Normal(name) => Some(name),
        _ => None,
    });
    if parts.next() != Some(OsStr::new("Volumes")) {
        return false;
    }
    let Some(volume) = parts.next() else {
        return false;
    };
    !Path::new("/Volumes").join(volume).is_dir()
}

pub fn status_of(problem: &std::io::Error, folder: &Path) -> FolderStatus {
    use std::io::ErrorKind;

    if matches!(problem.kind(), ErrorKind::PermissionDenied) || os_denied(problem) {
        return FolderStatus::Denied;
    }
    let gone = matches!(
        problem.kind(),
        ErrorKind::NotFound | ErrorKind::NotADirectory
    ) || os_gone(problem);
    if gone && !volume_missing(folder) {
        FolderStatus::Missing
    } else {
        FolderStatus::Unavailable
    }
}

#[cfg(unix)]
fn os_denied(problem: &std::io::Error) -> bool {
    matches!(problem.raw_os_error(), Some(libc::EACCES | libc::EPERM))
}

#[cfg(not(unix))]
fn os_denied(_: &std::io::Error) -> bool {
    false
}

#[cfg(unix)]
fn os_gone(problem: &std::io::Error) -> bool {
    matches!(problem.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR))
}

#[cfg(not(unix))]
fn os_gone(_: &std::io::Error) -> bool {
    false
}

pub fn list_folder_media(folder: &Path, limit: usize) -> FolderListing {
    list_folder_media_within(folder, limit, SCAN_CAP)
}

fn list_folder_media_within(folder: &Path, limit: usize, scan_cap: usize) -> FolderListing {
    if limit == 0 || !folder.is_absolute() {
        return FolderListing::with_status(FolderStatus::Unavailable);
    }
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(problem) => return FolderListing::with_status(status_of(&problem, folder)),
    };
    let mut kinds = KindBook::default();
    let mut newest = Newest::new(limit);
    let mut truncated = false;
    for (scanned, entry) in entries.enumerate() {
        if scanned >= scan_cap {
            truncated = true;
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        let name = entry.file_name();
        if hidden(&name) {
            continue;
        }
        let Ok(kind_of_entry) = entry.file_type() else {
            continue;
        };
        if !kind_of_entry.is_file() {
            continue;
        }
        let Some(kind) = kinds.kind_of(&name) else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        newest.offer(Ranked {
            order: scanned,
            file: file_from(path, &name, &meta, kind),
        });
    }
    FolderListing {
        status: FolderStatus::Ok,
        files: newest.newest_first(),
        truncated,
    }
}

pub fn still_a_regular_file(path: &Path) -> bool {
    path.is_absolute()
        && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file())
}

pub fn openable_media_file(path: &Path) -> bool {
    still_a_regular_file(path)
        && path
            .file_name()
            .is_some_and(|name| media_kind_of_name(name).is_some())
}

pub fn debounce_deadline(first: Instant, last: Instant) -> Instant {
    (last + SETTLE).min(first + LONGEST_WAIT)
}

fn debounce(changes: &mpsc::Receiver<()>, fire: impl Fn()) {
    while changes.recv().is_ok() {
        let first = Instant::now();
        let mut last = first;
        loop {
            let deadline = debounce_deadline(first, last);
            let wait = deadline.saturating_duration_since(Instant::now());
            match changes.recv_timeout(wait) {
                Ok(()) => last = Instant::now(),
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        fire();
    }
}

#[derive(Default)]
struct Shelf {
    listing: Option<Arc<FolderListing>>,
    listing_now: bool,
    stale: bool,
    used: Option<Instant>,
    notify: Option<Notify>,
}

struct Watch {
    folder: PathBuf,
    watcher: Option<FolderWatcher>,
    changes: Option<mpsc::Sender<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.changes.take();
        if let Some(watcher) = self.watcher.take() {
            watcher.stop();
        }
    }
}

#[derive(Default)]
struct Book {
    shelves: HashMap<PathBuf, Shelf>,
    watches: HashMap<u64, Watch>,
    next_watch: u64,
}

impl Book {
    fn watched(&self, folder: &Path) -> bool {
        self.watches.values().any(|watch| watch.folder == folder)
    }

    fn make_room(&mut self, keeping: &Path) {
        while self.shelves.len() > KEPT_FOLDERS {
            let oldest = self
                .shelves
                .iter()
                .filter(|(folder, shelf)| {
                    folder.as_path() != keeping && !shelf.listing_now && !self.watched(folder)
                })
                .min_by_key(|(_, shelf)| shelf.used)
                .map(|(folder, _)| folder.clone());
            match oldest {
                Some(folder) => {
                    self.shelves.remove(&folder);
                }
                None => return,
            }
        }
    }
}

type Lister = Arc<dyn Fn(&Path, usize) -> FolderListing + Send + Sync>;

#[derive(Clone)]
pub struct FolderMedia {
    book: Arc<Mutex<Book>>,
    list: Lister,
    limit: usize,
}

impl Default for FolderMedia {
    fn default() -> FolderMedia {
        FolderMedia::new()
    }
}

impl FolderMedia {
    pub fn new() -> FolderMedia {
        FolderMedia::with_lister(Arc::new(list_folder_media), FOLDER_MEDIA_LIMIT)
    }

    fn with_lister(list: Lister, limit: usize) -> FolderMedia {
        FolderMedia {
            book: Arc::new(Mutex::new(Book::default())),
            list,
            limit,
        }
    }

    pub fn shared() -> &'static FolderMedia {
        static SHARED: OnceLock<FolderMedia> = OnceLock::new();
        SHARED.get_or_init(FolderMedia::new)
    }

    pub fn listing(
        &self,
        folder: &Path,
        notify: impl FnOnce() -> Notify,
    ) -> Option<Arc<FolderListing>> {
        let (start, found) = {
            let mut book = self.book.lock();
            if !book.shelves.contains_key(folder) {
                book.shelves.insert(folder.to_path_buf(), Shelf::default());
            }
            let shelf = book.shelves.get_mut(folder)?;
            shelf.used = Some(Instant::now());
            if shelf.notify.is_none() {
                shelf.notify = Some(notify());
            }
            let start = (shelf.listing.is_none() || shelf.stale) && !shelf.listing_now;
            if start {
                shelf.listing_now = true;
                shelf.stale = false;
            }
            let found = shelf.listing.clone();
            if book.shelves.len() > KEPT_FOLDERS {
                book.make_room(folder);
            }
            (start, found)
        };
        if start {
            self.start_listing(folder.to_path_buf());
        }
        found
    }

    fn mark_stale(&self, folder: &Path) {
        let start = {
            let mut book = self.book.lock();
            let Some(shelf) = book.shelves.get_mut(folder) else {
                return;
            };
            shelf.stale = true;
            let start = !shelf.listing_now && shelf.notify.is_some();
            if start {
                shelf.listing_now = true;
                shelf.stale = false;
            }
            start
        };
        if start {
            self.start_listing(folder.to_path_buf());
        }
    }

    fn start_listing(&self, folder: PathBuf) {
        let me = self.clone();
        let job_folder = folder.clone();
        let started = crate::counted::thread_under(
            "ardia-folder-media",
            crate::counted::token(),
            move || me.list_until_settled(&job_folder),
        );
        if let Err(problem) = started {
            log::debug!("the downloads folder couldn't be listed: {problem}");
            if let Some(shelf) = self.book.lock().shelves.get_mut(&folder) {
                shelf.listing_now = false;
            }
        }
    }

    fn list_until_settled(&self, folder: &Path) {
        loop {
            let listing = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                (self.list)(folder, self.limit)
            }))
            .unwrap_or_else(|_| FolderListing::with_status(FolderStatus::Unavailable));
            let listing = Arc::new(listing);
            let (again, notify, changed_status) = {
                let mut book = self.book.lock();
                let Some(shelf) = book.shelves.get_mut(folder) else {
                    return;
                };
                let before = shelf.listing.as_ref().map(|old| old.status);
                let changed_status = (before != Some(listing.status)).then_some(listing.status);
                shelf.listing = Some(listing);
                let again = shelf.stale;
                shelf.stale = false;
                shelf.listing_now = again;
                (again, shelf.notify.clone(), changed_status)
            };
            if let Some(status) = changed_status {
                count_status(status);
            }
            if let Some(notify) = notify {
                notify();
            }
            if !again {
                return;
            }
        }
    }

    pub fn watch(&self, folder: &Path, notify: Notify) -> Option<FolderWatchToken> {
        let watched = folder.to_str()?.to_owned();
        if self.watching() >= MAX_WATCHES {
            log::debug!("too many Library folder watches; this one isn't followed");
            return None;
        }
        let (changes, changed) = mpsc::channel::<()>();
        let ping = Mutex::new(changes.clone());
        let watcher = FolderWatcher::new(Box::new(move |_| {
            let _ = ping.lock().send(());
        }));
        watcher.watch(vec![watched]);
        let me = self.clone();
        let fired_folder = folder.to_path_buf();
        let started = crate::counted::thread_under(
            "ardia-folder-media-watch",
            crate::counted::token(),
            move || debounce(&changed, || me.mark_stale(&fired_folder)),
        );
        if let Err(problem) = started {
            log::debug!("the downloads folder couldn't be watched: {problem}");
            watcher.stop();
            return None;
        }
        let watch = Watch {
            folder: folder.to_path_buf(),
            watcher: Some(watcher),
            changes: Some(changes),
        };
        let token = {
            let mut book = self.book.lock();
            if book.watches.len() >= MAX_WATCHES {
                drop(book);
                drop(watch);
                log::debug!("too many Library folder watches; this one isn't followed");
                return None;
            }
            book.next_watch += 1;
            let token = book.next_watch;
            book.watches.insert(token, watch);
            let shelf = book.shelves.entry(folder.to_path_buf()).or_default();
            shelf.used = Some(Instant::now());
            shelf.notify = Some(notify);
            token
        };
        self.mark_stale(folder);
        Some(FolderWatchToken(token))
    }

    pub fn stop_watch(&self, token: FolderWatchToken) {
        let ended = self.book.lock().watches.remove(&token.0);
        drop(ended);
    }

    pub fn watching(&self) -> usize {
        self.book.lock().watches.len()
    }
}

impl crate::coordinator::AppCoordinator {
    pub(crate) fn files_changed_notice(&self) -> Notify {
        let me = self.weak();
        Arc::new(move || {
            if let Some(coordinator) = me.upgrade() {
                coordinator.post(|c| c.signal.emit(ardia_ui::host_data::HostTopics::FILE_ICONS));
            }
        })
    }

    pub(crate) fn open_folder_media_file(&self, path: &Path) -> bool {
        let Some(verified) = verified_media_file(path) else {
            log::info!("a Library file changed before it opened, so it wasn't opened");
            return false;
        };
        let opened = open_regular_file(&verified.real_path);
        drop(verified.held);
        opened
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    device: u64,
    inode: u64,
}

#[cfg(unix)]
fn identity_of(meta: &std::fs::Metadata) -> FileIdentity {
    use std::os::unix::fs::MetadataExt as _;

    FileIdentity {
        device: meta.dev(),
        inode: meta.ino(),
    }
}

#[cfg(not(unix))]
fn identity_of(_: &std::fs::Metadata) -> FileIdentity {
    FileIdentity {
        device: 0,
        inode: 0,
    }
}

pub struct VerifiedFile {
    pub held: std::fs::File,
    pub real_path: PathBuf,
}

pub fn verified_media_file(path: &Path) -> Option<VerifiedFile> {
    if !openable_media_file(path) {
        return None;
    }
    let seen = std::fs::symlink_metadata(path).ok()?;
    open_as_seen(path, identity_of(&seen))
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

fn open_as_seen(path: &Path, seen: FileIdentity) -> Option<VerifiedFile> {
    let held = open_without_following(path).ok()?;
    let opened = held.metadata().ok()?;
    if !opened.file_type().is_file() || identity_of(&opened) != seen {
        return None;
    }
    let real_path = real_path_of(&held).unwrap_or_else(|| path.to_path_buf());
    let same_name = real_path.file_name() == path.file_name();
    (same_name && real_path.is_absolute() && openable_media_file(&real_path))
        .then_some(VerifiedFile { held, real_path })
}

#[cfg(target_os = "macos")]
fn real_path_of(file: &std::fs::File) -> Option<PathBuf> {
    use std::os::fd::AsRawFd as _;
    use std::os::unix::ffi::OsStrExt as _;

    let mut buffer = vec![0u8; libc::PATH_MAX as usize];
    let answered = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buffer.as_mut_ptr()) };
    if answered == -1 {
        return None;
    }
    let length = buffer.iter().position(|byte| *byte == 0)?;
    Some(PathBuf::from(OsStr::from_bytes(&buffer[..length])))
}

#[cfg(not(target_os = "macos"))]
fn real_path_of(_: &std::fs::File) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "macos")]
fn open_regular_file(path: &Path) -> bool {
    match ardia_engine::macos::platform::open_path(path).block() {
        Ok(opened) => opened,
        Err(problem) => {
            log::warn!("couldn't open a Library file: {problem}");
            false
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn open_regular_file(_: &Path) -> bool {
    log::info!("opening Library files isn't supported here yet");
    false
}

fn count_status(status: FolderStatus) {
    let field = match status {
        FolderStatus::Ok => return,
        FolderStatus::Denied => "library_folder_denied",
        FolderStatus::Missing => "library_folder_missing",
        FolderStatus::Unavailable => "library_folder_unavailable",
    };
    ardia_telemetry::counts::add(field, 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering as Atomic};

    fn scratch() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("ardia-folder-media-")
            .tempdir()
            .expect("a scratch folder under TMPDIR")
    }

    fn names(listing: &FolderListing) -> Vec<String> {
        listing.files.iter().map(|file| file.name.clone()).collect()
    }

    fn touch(path: &Path) {
        std::fs::write(path, b"x").expect("a scratch file");
    }

    #[test]
    fn only_top_level_regular_media_files_are_listed() {
        let dir = scratch();
        let folder = dir.path();
        touch(&folder.join("photo.png"));
        touch(&folder.join("clip.mov"));
        touch(&folder.join("song.mp3"));
        touch(&folder.join("notes.txt"));
        touch(&folder.join(".hidden.png"));
        std::fs::create_dir(folder.join("inside.png")).expect("a folder named like a picture");
        touch(&folder.join("inside.png").join("deep.png"));
        let listing = list_folder_media(folder, FOLDER_MEDIA_LIMIT);
        assert_eq!(listing.status, FolderStatus::Ok);
        let mut listed = names(&listing);
        listed.sort();
        assert_eq!(listed, ["clip.mov", "photo.png", "song.mp3"]);
        let kinds: HashMap<String, FileMediaKind> = listing
            .files
            .iter()
            .map(|file| (file.name.clone(), file.kind))
            .collect();
        assert_eq!(kinds["photo.png"], FileMediaKind::Image);
        assert_eq!(kinds["clip.mov"], FileMediaKind::Video);
        assert_eq!(kinds["song.mp3"], FileMediaKind::Audio);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_and_fifos_are_never_listed() {
        let dir = scratch();
        let folder = dir.path();
        let outside = scratch();
        touch(&outside.path().join("secret.png"));
        std::os::unix::fs::symlink(outside.path().join("secret.png"), folder.join("link.png"))
            .expect("a symlink");
        std::os::unix::fs::symlink(outside.path(), folder.join("linked-folder.png"))
            .expect("a folder symlink");
        let fifo = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(
            folder.join("pipe.png").as_os_str(),
        ))
        .expect("a fifo path");
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        touch(&folder.join("real.png"));
        let listing = list_folder_media(folder, FOLDER_MEDIA_LIMIT);
        assert_eq!(names(&listing), ["real.png"]);
        assert!(!still_a_regular_file(&folder.join("link.png")));
        assert!(!still_a_regular_file(&folder.join("pipe.png")));
        assert!(still_a_regular_file(&folder.join("real.png")));
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf8_keeps_its_real_path() {
        use std::os::unix::ffi::OsStrExt as _;

        let dir = scratch();
        let raw = OsStr::from_bytes(b"caf\xe9.png");
        let path = dir.path().join(raw);
        match std::fs::write(&path, b"x") {
            Ok(()) => {}
            Err(problem) if problem.raw_os_error() == Some(libc::EILSEQ) => return,
            Err(problem) => panic!("couldn't make a non-UTF-8 name: {problem}"),
        }
        let listing = list_folder_media(dir.path(), FOLDER_MEDIA_LIMIT);
        assert_eq!(listing.files.len(), 1);
        let file = &listing.files[0];
        assert_eq!(file.path, path);
        assert_eq!(file.name, "caf\u{FFFD}.png");
        assert!(still_a_regular_file(&file.path));
        assert_eq!(std::fs::read(&file.path).expect("the file opens"), b"x");
    }

    #[test]
    fn only_a_regular_media_file_may_be_opened() {
        let dir = scratch();
        let picture = dir.path().join("photo.png");
        let script = dir.path().join("run.command");
        let hidden_picture = dir.path().join(".photo.png");
        for path in [&picture, &script, &hidden_picture] {
            touch(path);
        }
        assert!(openable_media_file(&picture));
        assert!(!openable_media_file(&script));
        assert!(!openable_media_file(&hidden_picture));
        assert!(!openable_media_file(&dir.path().join("gone.png")));
        assert!(!openable_media_file(Path::new("relative.png")));
    }

    #[cfg(unix)]
    #[test]
    fn a_picked_file_swapped_after_its_check_is_never_handed_on() {
        let dir = scratch();
        let picked = dir.path().join("photo.png");
        let other = dir.path().join("other.png");
        let outside = scratch();
        let secret = outside.path().join("secret.png");
        for path in [&picked, &other, &secret] {
            touch(path);
        }
        let seen = identity_of(&std::fs::symlink_metadata(&picked).expect("checked"));
        let verified = open_as_seen(&picked, seen).expect("the file it checked");
        assert_eq!(verified.real_path.file_name(), picked.file_name());
        assert!(verified.real_path.ends_with("photo.png"));
        drop(verified);

        std::fs::rename(&other, &picked).expect("swapped for another file");
        assert!(open_as_seen(&picked, seen).is_none());

        std::fs::remove_file(&picked).expect("removed");
        std::os::unix::fs::symlink(&secret, &picked).expect("swapped for a symlink");
        let secret_seen = identity_of(&std::fs::metadata(&secret).expect("the target"));
        assert!(open_as_seen(&picked, seen).is_none());
        assert!(open_as_seen(&picked, secret_seen).is_none());
        assert!(verified_media_file(&picked).is_none());

        std::fs::remove_file(&picked).expect("removed");
        let fifo =
            std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(picked.as_os_str()))
                .expect("a fifo path");
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(verified_media_file(&picked).is_none());
        assert!(open_as_seen(&picked, seen).is_none());
    }

    #[test]
    fn only_a_visible_media_file_is_verified_for_opening() {
        let dir = scratch();
        let picture = dir.path().join("photo.png");
        let script = dir.path().join("run.command");
        for path in [&picture, &script] {
            touch(path);
        }
        assert!(verified_media_file(&picture).is_some());
        assert!(verified_media_file(&script).is_none());
        assert!(verified_media_file(&dir.path().join("gone.png")).is_none());
    }

    #[test]
    fn a_name_cannot_hide_its_extension_behind_direction_marks() {
        let dir = scratch();
        let sneaky = "invoice\u{202E}gnp.exe.png";
        touch(&dir.path().join(sneaky));
        let listing = list_folder_media(dir.path(), FOLDER_MEDIA_LIMIT);
        assert_eq!(names(&listing), ["invoicegnp.exe.png"]);
        assert_eq!(listing.files[0].path, dir.path().join(sneaky));
        assert_eq!(
            shown_name(OsStr::new("a\u{2066}b\u{0007}c\u{200F}d\u{0085}.png")),
            "abcd.png"
        );
    }

    #[test]
    fn names_drop_invisible_and_line_breaking_characters() {
        assert_eq!(
            shown_name(OsStr::new(
                "a\u{200B}b\u{2028}c\u{FEFF}d\u{2060}e\u{180E}f\u{FFF9}.png"
            )),
            "abcdef.png"
        );
        assert_eq!(shown_name(OsStr::new("line\nbreak\r.png")), "linebreak.png");
    }

    #[test]
    fn a_long_or_unknown_extension_is_never_looked_up_or_kept() {
        let mut kinds = KindBook::default();
        assert_eq!(
            kinds.kind_of(OsStr::new("clip.averyveryverylongextension")),
            None
        );
        assert_eq!(kinds.kind_of(OsStr::new("noextension")), None);
        assert_eq!(kinds.kind_of(OsStr::new("trailing.")), None);
        assert!(kinds.known.is_empty());
        assert_eq!(
            kinds.kind_of(OsStr::new("Photo.PNG")),
            Some(FileMediaKind::Image)
        );
        assert_eq!(kinds.known.len(), 1);
        assert_eq!(media_kind_of_name(OsStr::new(".photo.png")), None);
        assert_eq!(
            media_kind_of_name(OsStr::new("song.mp3")),
            Some(FileMediaKind::Audio)
        );
    }

    #[test]
    fn asking_again_reuses_the_notice_it_already_has() {
        let dir = scratch();
        let (media, _, _) = counting();
        let made = Arc::new(AtomicUsize::new(0));
        for _ in 0..5 {
            let made = Arc::clone(&made);
            media.listing(dir.path(), move || {
                made.fetch_add(1, Atomic::SeqCst);
                Arc::new(|| {})
            });
        }
        assert_eq!(made.load(Atomic::SeqCst), 1);
    }

    #[test]
    fn many_folders_keep_only_a_few_listings() {
        let dirs: Vec<tempfile::TempDir> = (0..KEPT_FOLDERS + 6).map(|_| scratch()).collect();
        let (media, _, _) = counting();
        for dir in &dirs {
            media.listing(dir.path(), || Arc::new(|| {}));
        }
        assert!(settle_until(
            || media
                .book
                .lock()
                .shelves
                .values()
                .all(|shelf| !shelf.listing_now),
            Duration::from_secs(5)
        ));
        media.listing(dirs[0].path(), || Arc::new(|| {}));
        assert!(media.book.lock().shelves.len() <= KEPT_FOLDERS);
    }

    #[test]
    fn watches_asked_for_at_once_never_pass_the_cap() {
        let dir = scratch();
        let (media, _, notify) = counting();
        let tokens = Arc::new(Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for _ in 0..4 {
                let (media, notify, tokens, dir) = (&media, &notify, Arc::clone(&tokens), &dir);
                scope.spawn(move || {
                    for _ in 0..MAX_WATCHES / 2 {
                        if let Some(token) = media.watch(dir.path(), Arc::clone(notify)) {
                            tokens.lock().push(token);
                        }
                    }
                });
            }
        });
        assert!(media.watching() <= MAX_WATCHES);
        for token in tokens.lock().drain(..) {
            media.stop_watch(token);
        }
        assert_eq!(media.watching(), 0);
    }

    #[test]
    fn the_newest_files_are_kept_newest_first() {
        let dir = scratch();
        for index in 0..12 {
            touch(&dir.path().join(format!("{index:02}.png")));
        }
        let listing = list_folder_media(dir.path(), 5);
        assert_eq!(listing.files.len(), 5);
        assert!(
            listing
                .files
                .windows(2)
                .all(|pair| pair[0].added_ms >= pair[1].added_ms)
        );
        let mut heap = Newest::new(3);
        for (order, added) in [5, 1, 9, 7, 3, 8].into_iter().enumerate() {
            heap.offer(Ranked {
                order,
                file: FolderFile {
                    path: PathBuf::from(format!("/f/{added}.png")),
                    name: format!("{added}.png"),
                    size: 1,
                    added_ms: added,
                    modified_ms: added,
                    kind: FileMediaKind::Image,
                },
            });
        }
        let kept: Vec<i64> = heap.newest_first().iter().map(|f| f.added_ms).collect();
        assert_eq!(kept, [9, 8, 7]);
    }

    #[test]
    fn a_huge_folder_returns_at_most_the_limit_quickly() {
        let dir = scratch();
        for index in 0..25_000 {
            let name = if index % 2 == 0 {
                format!("shot-{index}.png")
            } else {
                format!("doc-{index}.txt")
            };
            std::fs::File::create(dir.path().join(name)).expect("a scratch file");
        }
        let started = Instant::now();
        let listing = list_folder_media(dir.path(), FOLDER_MEDIA_LIMIT);
        let took = started.elapsed();
        assert_eq!(listing.status, FolderStatus::Ok);
        assert_eq!(listing.files.len(), FOLDER_MEDIA_LIMIT);
        assert!(listing.truncated, "the scan stops at the cap");
        assert!(took < Duration::from_millis(200), "listing took {took:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_read_is_denied() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = scratch();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).expect("a folder");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000))
            .expect("chmod 000");
        let status = list_folder_media(&locked, FOLDER_MEDIA_LIMIT).status;
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700))
            .expect("chmod back");
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        assert_eq!(status, FolderStatus::Denied);
    }

    #[test]
    fn a_deleted_folder_is_missing_and_a_missing_volume_is_unavailable() {
        let dir = scratch();
        let gone = dir.path().join("gone");
        std::fs::create_dir(&gone).expect("a folder");
        std::fs::remove_dir(&gone).expect("deleted");
        assert_eq!(
            list_folder_media(&gone, FOLDER_MEDIA_LIMIT).status,
            FolderStatus::Missing
        );
        let file = dir.path().join("plain.txt");
        touch(&file);
        assert_eq!(
            list_folder_media(&file, FOLDER_MEDIA_LIMIT).status,
            FolderStatus::Missing
        );
        assert_eq!(
            list_folder_media(
                Path::new("/Volumes/NoSuchArdiaVolume/x"),
                FOLDER_MEDIA_LIMIT
            )
            .status,
            FolderStatus::Unavailable
        );
        assert_eq!(
            list_folder_media(Path::new("relative/Downloads"), FOLDER_MEDIA_LIMIT).status,
            FolderStatus::Unavailable
        );
        assert_eq!(
            list_folder_media(dir.path(), 0).status,
            FolderStatus::Unavailable
        );
    }

    #[test]
    fn a_burst_settles_after_the_quiet_time_and_never_waits_past_a_second() {
        let first = Instant::now();
        assert_eq!(debounce_deadline(first, first), first + SETTLE);
        let later = first + Duration::from_millis(900);
        assert_eq!(debounce_deadline(first, later), first + LONGEST_WAIT);
    }

    fn counting() -> (FolderMedia, Arc<AtomicUsize>, Notify) {
        let lists = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&lists);
        let media = FolderMedia::with_lister(
            Arc::new(move |folder, limit| {
                counted.fetch_add(1, Atomic::SeqCst);
                list_folder_media(folder, limit)
            }),
            FOLDER_MEDIA_LIMIT,
        );
        (media, lists, Arc::new(|| {}))
    }

    fn settle_until(done: impl Fn() -> bool, within: Duration) -> bool {
        let until = Instant::now() + within;
        while Instant::now() < until {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        done()
    }

    #[test]
    fn a_listing_runs_off_the_asking_thread_and_is_kept() {
        let dir = scratch();
        touch(&dir.path().join("a.png"));
        let (media, lists, notify) = counting();
        let asking = std::thread::current().id();
        let seen = Arc::new(Mutex::new(None));
        let seen_by = Arc::clone(&seen);
        let notify_seen: Notify = Arc::new(move || {
            *seen_by.lock() = Some(std::thread::current().id());
        });
        assert!(media.listing(dir.path(), || notify_seen).is_none());
        assert!(settle_until(
            || seen.lock().is_some(),
            Duration::from_secs(5)
        ));
        assert_ne!(*seen.lock(), Some(asking));
        let listing = media.listing(dir.path(), || notify).expect("kept");
        assert_eq!(names(&listing), ["a.png"]);
        assert_eq!(lists.load(Atomic::SeqCst), 1);
    }

    #[test]
    fn a_lister_that_panics_leaves_the_folder_unavailable_and_listable_again() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let media = FolderMedia::with_lister(
            Arc::new(move |_, _| {
                counted.fetch_add(1, Atomic::SeqCst);
                panic!("a lister broke");
            }),
            FOLDER_MEDIA_LIMIT,
        );
        let folder = Path::new("/nowhere/Downloads");
        assert!(media.listing(folder, || Arc::new(|| {})).is_none());
        assert!(settle_until(
            || media
                .listing(folder, || Arc::new(|| {}))
                .is_some_and(|listing| listing.status == FolderStatus::Unavailable),
            Duration::from_secs(5)
        ));
        media.mark_stale(folder);
        assert!(settle_until(
            || calls.load(Atomic::SeqCst) >= 2,
            Duration::from_secs(5)
        ));
    }

    #[test]
    fn watches_are_capped_and_each_stopped_watch_ends_its_thread() {
        let dir = scratch();
        let (media, _, notify) = counting();
        let baseline = Arc::strong_count(&media.book);
        let tokens: Vec<FolderWatchToken> = (0..MAX_WATCHES)
            .map(|_| {
                media
                    .watch(dir.path(), Arc::clone(&notify))
                    .expect("a watch")
            })
            .collect();
        assert!(media.watch(dir.path(), Arc::clone(&notify)).is_none());
        for token in tokens {
            media.stop_watch(token);
        }
        assert_eq!(media.watching(), 0);
        assert!(settle_until(
            || Arc::strong_count(&media.book) == baseline,
            Duration::from_secs(5)
        ));
        let again = media
            .watch(dir.path(), notify)
            .expect("room after stopping");
        media.stop_watch(again);
    }

    #[test]
    fn a_watched_folder_relists_once_per_burst_survives_recreation_and_stops() {
        let dir = scratch();
        let folder = dir.path().join("Downloads");
        std::fs::create_dir(&folder).expect("a folder");
        let (media, lists, notify) = counting();
        let token = media.watch(&folder, notify).expect("watching");
        assert!(settle_until(
            || lists.load(Atomic::SeqCst) == 1,
            Duration::from_secs(5)
        ));
        std::thread::sleep(Duration::from_millis(400));
        for index in 0..8 {
            touch(&folder.join(format!("burst-{index}.png")));
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(settle_until(
            || lists.load(Atomic::SeqCst) >= 2,
            Duration::from_secs(5)
        ));
        std::thread::sleep(Duration::from_millis(1500));
        let after_burst = lists.load(Atomic::SeqCst);
        assert!(
            (2..=3).contains(&after_burst),
            "eight changes coalesce into one relist, two if the system splits the burst: {after_burst}"
        );

        std::fs::remove_dir_all(&folder).expect("deleted");
        assert!(settle_until(
            || lists.load(Atomic::SeqCst) > after_burst,
            Duration::from_secs(5)
        ));
        std::thread::sleep(Duration::from_millis(1200));
        std::fs::create_dir(&folder).expect("recreated");
        touch(&folder.join("back.png"));
        let before = lists.load(Atomic::SeqCst);
        assert!(settle_until(
            || lists.load(Atomic::SeqCst) > before,
            Duration::from_secs(6)
        ));
        assert!(settle_until(
            || {
                media
                    .listing(&folder, || Arc::new(|| {}))
                    .is_some_and(|listing| names(&listing).contains(&"back.png".to_owned()))
            },
            Duration::from_secs(5)
        ));

        media.stop_watch(token);
        assert_eq!(media.watching(), 0);
        std::thread::sleep(Duration::from_millis(1200));
        let stopped = lists.load(Atomic::SeqCst);
        touch(&folder.join("after-stop.png"));
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(lists.load(Atomic::SeqCst), stopped);
    }
}
