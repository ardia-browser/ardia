use std::io::Read;
use std::path::{Path, PathBuf};

use ardia_fs::durable::{self, Options, Recovered, Source, Validate};
use ardia_state::{DataDir, PersistError};
use serde::de::DeserializeOwned;

use crate::opened_file::Opened;

pub const RESTORED_FROM_BACKUP: &str = "state_file_restored_from_backup";
pub const MOST_KEPT_ASIDE: usize = 3;
const UNREADABLE: &str = "-unreadable-";

pub fn string_map(bytes: &[u8]) -> bool {
    serde_json::from_slice::<std::collections::BTreeMap<String, String>>(bytes).is_ok()
}

pub fn json_object(bytes: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(bytes).is_ok_and(|doc| doc.is_object())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    Queued,
    NowUnderCallersLock,
}

pub fn read_recovering(
    path: &Path,
    max_bytes: u64,
    valid: Validate,
    restore: Restore,
) -> std::io::Result<Recovered> {
    let recovered = durable::read_recovering(path, max_bytes, valid)?;
    if recovered.from == Source::Backup
        && let Some(bytes) = recovered.bytes.as_deref()
    {
        let name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        log::warn!("[state] {name} was unreadable; read its last good copy");
        ardia_telemetry::counts::count(RESTORED_FROM_BACKUP);
        let options = Options::PLAIN.private();
        match restore {
            Restore::Queued => {
                durable::restore_later(path.to_path_buf(), bytes.to_vec(), options, valid);
            }
            Restore::NowUnderCallersLock => {
                if let Err(problem) = durable::replace(path, bytes, options) {
                    log::warn!("[state] couldn't put the last good copy of {name} back: {problem}");
                }
            }
        }
    }
    Ok(recovered)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Saved<T> {
    Missing,
    Damaged,
    Good(T),
}

fn folder_and_name(path: &Path) -> Result<(DataDir, &str), PersistError> {
    match (
        path.parent(),
        path.file_name().and_then(|name| name.to_str()),
    ) {
        (Some(folder), Some(name)) => Ok((DataDir::new(folder), name)),
        _ => Err(PersistError::BadName(path.display().to_string())),
    }
}

pub fn read_saved_object<T: DeserializeOwned>(
    path: &Path,
    max_bytes: usize,
) -> Result<Saved<T>, PersistError> {
    ardia_profile::strict::blocking(ardia_profile::strict::Blocking::File);
    let (file, meta) = match crate::opened_file::open(path, crate::opened_file::Links::Refuse) {
        Opened::File(file, meta) => (file, meta),
        Opened::Missing => return Ok(Saved::Missing),
        Opened::Failed(error) if error.kind() == std::io::ErrorKind::NotADirectory => {
            return Ok(Saved::Missing);
        }
        Opened::Failed(error) => return Err(error.into()),
    };
    if !meta.is_file() {
        return Err(std::io::Error::other("not a regular file").into());
    }
    let mut bytes = Vec::new();
    file.take(max_bytes as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes || !bytes.trim_ascii_start().starts_with(b"{") {
        return Ok(Saved::Damaged);
    }
    Ok(serde_json::from_slice(&bytes).map_or(Saved::Damaged, Saved::Good))
}

fn copy_prefix(name: &str) -> String {
    let stem = name.strip_suffix(".json").unwrap_or(name);
    format!("{stem}{UNREADABLE}")
}

fn made(copy: &str, prefix: &str) -> Option<(i64, u64)> {
    let numbers = copy.strip_prefix(prefix)?.strip_suffix(".json")?;
    let (at_ms, nth) = numbers.rsplit_once('-')?;
    Some((at_ms.parse().ok()?, nth.parse().ok()?))
}

fn copies_oldest_first(folder: &DataDir, name: &str) -> std::io::Result<Vec<String>> {
    let prefix = copy_prefix(name);
    let mut copies = folder.try_list(&prefix)?;
    copies.sort_by_key(|copy| made(copy, &prefix));
    Ok(copies)
}

pub fn kept_aside(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let (folder, name) = folder_and_name(path).map_err(std::io::Error::other)?;
    Ok(copies_oldest_first(&folder, name)?
        .into_iter()
        .map(|copy| path.with_file_name(copy))
        .collect())
}

pub fn keep_aside(path: &Path) -> Result<(), PersistError> {
    keep_aside_at(path, crate::telemetry_events::now_ms())
}

fn keep_aside_at(path: &Path, now_ms: i64) -> Result<(), PersistError> {
    let (folder, name) = folder_and_name(path)?;
    let older = copies_oldest_first(&folder, name).unwrap_or_else(|problem| {
        log::warn!("[state] couldn't list the damaged copies of {name}: {problem}");
        Vec::new()
    });
    let after_older = older
        .last()
        .and_then(|copy| made(copy, &copy_prefix(name)))
        .map_or(now_ms, |(at_ms, _)| now_ms.max(at_ms.saturating_add(1)));
    let Some(newest) = folder.keep_aside(name, after_older)? else {
        return Ok(());
    };
    log::warn!("[state] {name} was damaged; kept it as {newest}");
    let extra = older.len().saturating_sub(MOST_KEPT_ASIDE - 1);
    for old in &older[..extra] {
        if let Err(problem) = std::fs::remove_file(path.with_file_name(old)) {
            log::warn!("[state] couldn't remove an old damaged copy of {name}: {problem}");
        }
    }
    Ok(())
}

pub fn remove_kept_aside(path: &Path) -> std::io::Result<()> {
    for copy in kept_aside(path)? {
        match std::fs::remove_file(copy) {
            Err(problem) if problem.kind() != std::io::ErrorKind::NotFound => return Err(problem),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn damage_and_keep(path: &Path, times_ms: impl IntoIterator<Item = i64>) {
        for (n, at_ms) in times_ms.into_iter().enumerate() {
            std::fs::write(path, format!("damaged {n}")).expect("damage");
            keep_aside_at(path, at_ms).expect("kept");
        }
    }

    fn kept_contents(path: &Path) -> Vec<String> {
        kept_aside(path)
            .expect("listed")
            .iter()
            .map(|copy| std::fs::read_to_string(copy).expect("copy"))
            .collect()
    }

    #[test]
    fn only_the_newest_damaged_copies_are_kept_and_all_can_be_removed() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("doc.json");
        damage_and_keep(&path, 1_795_000_000_000..1_795_000_000_005);
        assert_eq!(
            kept_contents(&path),
            ["damaged 2", "damaged 3", "damaged 4"]
        );
        remove_kept_aside(&path).expect("removed");
        assert!(kept_contents(&path).is_empty());
        assert!(path.exists(), "only the copies go");
    }

    #[test]
    fn the_newest_copies_stay_when_the_clock_goes_back_and_stays_there() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("doc.json");
        damage_and_keep(&path, [5_000, 6_000, 7_000, 1_000, 1_001, 1_002]);
        assert_eq!(
            kept_contents(&path),
            ["damaged 3", "damaged 4", "damaged 5"]
        );
    }

    #[test]
    fn copies_already_named_in_the_same_millisecond_are_ordered_by_number() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("doc.json");
        for n in 8..=11 {
            let name = ardia_state::persistence::aside_name("doc.json", 7, n);
            std::fs::write(dir.path().join(name), format!("number {n}")).expect("copy");
        }
        assert_eq!(
            kept_contents(&path),
            ["number 8", "number 9", "number 10", "number 11"]
        );
        damage_and_keep(&path, [7]);
        assert_eq!(
            kept_contents(&path),
            ["number 10", "number 11", "damaged 0"]
        );
    }

    #[test]
    fn a_folder_that_is_not_there_has_no_copies_to_remove() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("missing").join("doc.json");
        assert!(kept_contents(&path).is_empty());
        remove_kept_aside(&path).expect("nothing to remove");
    }

    #[cfg(unix)]
    #[test]
    fn removing_the_copies_fails_when_their_folder_cannot_be_listed() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().expect("dir");
        let folder = dir.path().join("plugin");
        std::fs::create_dir(&folder).expect("folder");
        let path = folder.join("doc.json");
        damage_and_keep(&path, [1]);
        let set_mode = |mode| {
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).expect("mode");
        };
        set_mode(0o300);
        let removed = remove_kept_aside(&path);
        set_mode(0o700);
        assert_eq!(
            removed.expect_err("copies are still there").kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert_eq!(kept_contents(&path), ["damaged 0"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_is_refused_and_what_it_points_to_is_never_read() {
        let dir = tempfile::tempdir().expect("dir");
        let elsewhere = dir.path().join("elsewhere.json");
        std::fs::write(&elsewhere, r#"{"a": 1}"#).expect("target");
        let path = dir.path().join("doc.json");
        std::os::unix::fs::symlink(&elsewhere, &path).expect("link");
        assert!(read_saved_object::<serde_json::Value>(&path, 1024).is_err());
    }

    #[test]
    fn a_truncated_file_restores_its_last_good_copy_and_counts_it_once() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("doc.json");
        let options = durable::Options::keeping_backup(json_object);
        durable::replace(&path, br#"{"a": 1}"#, options).expect("first");
        durable::replace(&path, br#"{"a": 2}"#, options).expect("second");
        std::fs::write(&path, br#"{"a": "#).expect("truncate");
        let _telemetry = ardia_telemetry::test_client::start_isolated(true);
        let first =
            read_recovering(&path, 1024, json_object, Restore::NowUnderCallersLock).expect("read");
        let second =
            read_recovering(&path, 1024, json_object, Restore::NowUnderCallersLock).expect("read");
        assert_eq!(first.bytes.as_deref(), Some(&br#"{"a": 1}"#[..]));
        assert_eq!(first.from, Source::Backup);
        assert_eq!(second.from, Source::Primary, "the good copy was put back");
        assert_eq!(second.bytes, first.bytes);
        let counts = ardia_telemetry::counts::take(crate::counted::current_period().as_ref());
        assert_eq!(
            counts
                .get(RESTORED_FROM_BACKUP)
                .and_then(serde_json::Value::as_u64),
            Some(1)
        );
    }

    #[test]
    fn a_queued_restore_never_overwrites_a_newer_queued_save() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("doc.json");
        let options = durable::Options::keeping_backup(json_object);
        durable::replace(&path, br#"{"a": 1}"#, options).expect("first");
        durable::replace(&path, br#"{"a": 2}"#, options).expect("second");
        std::fs::write(&path, br#"{"a": "#).expect("truncate");
        let held = durable::refuse_writes_to(&path);
        let read = read_recovering(&path, 1024, json_object, Restore::Queued).expect("read");
        assert_eq!(read.bytes.as_deref(), Some(&br#"{"a": 1}"#[..]));
        drop(held);
        durable::save_later(path.clone(), br#"{"a": 3}"#.to_vec(), options);
        assert!(durable::flush_path(
            &path,
            std::time::Duration::from_secs(10)
        ));
        assert_eq!(std::fs::read(&path).expect("read"), br#"{"a": 3}"#);
    }

    #[test]
    fn a_queued_restore_puts_the_good_copy_back_when_nothing_newer_landed() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("doc.json");
        let options = durable::Options::keeping_backup(json_object);
        durable::replace(&path, br#"{"a": 1}"#, options).expect("first");
        durable::replace(&path, br#"{"a": 2}"#, options).expect("second");
        std::fs::write(&path, br#"{"a": "#).expect("truncate");
        let other = dir.path().join("other.json");
        let stuck = durable::refuse_writes_to(&other);
        durable::save_later(other.clone(), br#"{"b": 1}"#.to_vec(), options);
        read_recovering(&path, 1024, json_object, Restore::Queued).expect("read");
        assert!(
            durable::flush_path(&path, std::time::Duration::from_secs(10)),
            "another file's refused save held this restore"
        );
        assert_eq!(std::fs::read(&path).expect("read"), br#"{"a": 1}"#);
        drop(stuck);
        assert!(durable::flush_path(
            &other,
            std::time::Duration::from_secs(10)
        ));
    }
}
