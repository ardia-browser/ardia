use std::ffi::OsString;
use std::fs::{File, remove_file};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ::fs::durable::{self, new_private_file};
use ::fs::opened_file::{Links, Opened, is_link_error, open as open_file};

use super::frustration::{self, Carried, MAX_EXIT_MARKER_BYTES};

pub(super) enum MarkerRead {
    Missing,
    Transient(std::io::Error),
    Rejected,
    Bytes(Vec<u8>),
}

pub(super) fn read_stream(mut reader: impl Read, capacity: usize, limit: u64) -> MarkerRead {
    let cap = capacity.min(usize::try_from(limit).unwrap_or(usize::MAX));
    let mut bytes = Vec::with_capacity(cap);
    match reader
        .by_ref()
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
    {
        Ok(_) if bytes.len() as u64 <= limit => MarkerRead::Bytes(bytes),
        Ok(_) => MarkerRead::Rejected,
        Err(problem) => MarkerRead::Transient(problem),
    }
}

pub(super) fn read_opened(opened: Opened, limit: u64) -> MarkerRead {
    let (file, meta) = match opened {
        Opened::Missing => return MarkerRead::Missing,
        Opened::Failed(problem) if is_link_error(&problem) => return MarkerRead::Rejected,
        Opened::Failed(problem) => return MarkerRead::Transient(problem),
        Opened::File(file, meta) => (file, meta),
    };
    if !meta.is_file() || meta.len() > limit {
        drop(file);
        return MarkerRead::Rejected;
    }
    let capacity = usize::try_from(meta.len()).unwrap_or(0);
    read_stream(file, capacity, limit)
}

pub(super) fn read_with(
    path: &Path,
    now_ms: u64,
    read: impl FnOnce(&Path) -> MarkerRead,
    remove: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Option<Carried> {
    let bytes = match read(path) {
        MarkerRead::Missing => return None,
        MarkerRead::Transient(problem) => {
            log::debug!("the exit marker wasn't read: {problem}");
            return None;
        }
        MarkerRead::Rejected => None,
        MarkerRead::Bytes(bytes) => Some(bytes),
    };
    let removed = match remove(path) {
        Ok(()) => true,
        Err(problem) => {
            log::debug!(
                "the exit marker at {} wasn't removed: {problem}",
                path.display()
            );
            false
        }
    };
    let bytes = bytes.filter(|_| removed)?;
    let marker = std::str::from_utf8(&bytes).ok()?;
    frustration::read_exit_marker(marker, now_ms)
}

pub(super) fn read_with_remove(
    path: &Path,
    now_ms: u64,
    remove: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Option<Carried> {
    read_with(
        path,
        now_ms,
        |path| read_opened(open_file(path, Links::Refuse), MAX_EXIT_MARKER_BYTES as u64),
        remove,
    )
}

pub(super) fn read_file(path: &Path, now_ms: u64) -> Option<Carried> {
    read_with_remove(path, now_ms, |path| remove_file(path))
}

#[derive(Debug)]
pub(super) struct WriteError {
    pub(super) cause: std::io::Error,
    pub(super) leftover: Option<(PathBuf, std::io::Error)>,
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.cause)?;
        if let Some((path, cleanup)) = &self.leftover {
            write!(
                f,
                "; staged file {} could not be removed: {cleanup}",
                path.display()
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for WriteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

static STAGED_SEQ: AtomicU64 = AtomicU64::new(0);

fn staged_path(path: &Path) -> std::io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the exit marker path names no file",
        )
    })?;
    let mut staged = OsString::from(".");
    staged.push(name);
    staged.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        STAGED_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(path.with_file_name(staged))
}

fn create_staged(path: &Path) -> std::io::Result<(PathBuf, File)> {
    let mut last_error = None;
    for _ in 0..8 {
        let staged = staged_path(path)?;
        match new_private_file(&staged) {
            Ok(file) => return Ok((staged, file)),
            Err(problem) if problem.kind() == std::io::ErrorKind::AlreadyExists => {
                last_error = Some(problem);
            }
            Err(problem) => return Err(problem),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not allocate a staged exit marker path",
        )
    }))
}

fn rollback_staged(
    staged: PathBuf,
    cause: std::io::Error,
    remove: impl FnOnce(&Path) -> std::io::Result<()>,
) -> WriteError {
    let leftover = match remove(&staged) {
        Ok(()) => None,
        Err(cleanup) => Some((staged, cleanup)),
    };
    WriteError { cause, leftover }
}

pub(super) fn write_with(
    path: &Path,
    marker: &str,
    write: impl FnOnce(&mut File, &[u8]) -> std::io::Result<()>,
    publish: impl FnOnce(File, &Path, &Path) -> std::io::Result<()>,
    remove: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), WriteError> {
    if marker.len() > MAX_EXIT_MARKER_BYTES {
        return Err(WriteError {
            cause: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the exit marker exceeds the size limit",
            ),
            leftover: None,
        });
    }
    let (staged, mut file) = create_staged(path).map_err(|cause| WriteError {
        cause,
        leftover: None,
    })?;
    if let Err(cause) = write(&mut file, marker.as_bytes()) {
        drop(file);
        return Err(rollback_staged(staged, cause, remove));
    }
    if let Err(cause) = publish(file, &staged, path) {
        return Err(rollback_staged(staged, cause, remove));
    }
    Ok(())
}

pub(super) fn write_file(path: &Path, marker: &str) -> Result<(), WriteError> {
    write_with(
        path,
        marker,
        |file, bytes| file.write_all(bytes),
        |file, staged, target| durable::rename(file, staged, target).map(|_| ()),
        |path| remove_file(path),
    )
}
