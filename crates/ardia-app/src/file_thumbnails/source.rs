use std::path::Path;
use std::time::SystemTime;

use super::{MAX_SOURCE_BYTES, ThumbFailure, platform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Identity {
    pub(super) device: u64,
    pub(super) inode: u64,
    pub(super) size: u64,
    pub(super) modified: Option<SystemTime>,
}

#[cfg(unix)]
pub(super) fn identity_of(meta: &std::fs::Metadata) -> Identity {
    use std::os::unix::fs::MetadataExt as _;

    Identity {
        device: meta.dev(),
        inode: meta.ino(),
        size: meta.len(),
        modified: meta.modified().ok(),
    }
}

#[cfg(not(unix))]
pub(super) fn identity_of(meta: &std::fs::Metadata) -> Identity {
    Identity {
        device: 0,
        inode: 0,
        size: meta.len(),
        modified: meta.modified().ok(),
    }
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
    if platform::dataless(&meta) {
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

pub(super) fn open_checked(path: &Path) -> Result<(std::fs::File, Identity), ThumbFailure> {
    let (_, seen) = checked_source(path)?;
    let file = open_without_following(path).map_err(|problem| open_failure(&problem))?;
    let opened = file.metadata().map_err(|_| ThumbFailure::Unreadable)?;
    if !opened.file_type().is_file() || platform::dataless(&opened) {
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
