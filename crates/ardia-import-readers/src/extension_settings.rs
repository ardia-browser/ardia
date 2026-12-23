use std::collections::BTreeMap;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const SETTINGS_BYTES: u64 = 512 * 1024 * 1024;
const COPY_TRIES: usize = 5;
const COPY_RETRY: Duration = Duration::from_millis(200);
const NOT_COPIED: [&str; 3] = ["LOCK", "LOG", "LOG.old"];

fn folders(id: &str) -> Result<[PathBuf; 4]> {
    if !crate::extensions::is_extension_id(id) {
        return Err(Error::new(ErrorKind::InvalidInput, "not an extension id"));
    }
    let database = format!("chrome-extension_{id}_0.indexeddb");
    Ok([
        Path::new("Local Extension Settings").join(id),
        Path::new("Sync Extension Settings").join(id),
        Path::new("IndexedDB").join(format!("{database}.leveldb")),
        Path::new("IndexedDB").join(format!("{database}.blob")),
    ])
}

fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir())
}

fn files(folder: &Path) -> Result<BTreeMap<PathBuf, u64>> {
    let mut found = BTreeMap::new();
    let mut left = vec![PathBuf::new()];
    while let Some(inside) = left.pop() {
        for entry in std::fs::read_dir(folder.join(&inside))? {
            let entry = entry?;
            let path = inside.join(entry.file_name());
            let kind = entry.file_type()?;
            if kind.is_dir() {
                left.push(path);
            } else if kind.is_file() && !NOT_COPIED.iter().any(|name| entry.file_name() == *name) {
                let only_grows = path.extension().is_some_and(|kind| kind == "log");
                let size = if only_grows {
                    0
                } else {
                    entry.metadata()?.len()
                };
                found.insert(path, size);
            }
        }
    }
    Ok(found)
}

fn listing(source: &Path, folders: &[PathBuf]) -> Result<Vec<BTreeMap<PathBuf, u64>>> {
    folders.iter().map(|f| files(&source.join(f))).collect()
}

fn copy_files(source: &Path, folders: &[PathBuf], to: &Path, quit: &AtomicBool) -> Result<bool> {
    let before = listing(source, folders)?;
    let mut left = SETTINGS_BYTES;
    for (n, (folder, files)) in folders.iter().zip(&before).enumerate() {
        std::fs::create_dir(to.join(n.to_string()))?;
        for file in files.keys() {
            let target = to.join(n.to_string()).join(file);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let from = source.join(folder).join(file);
            crate::sqlite::bounded_copy_chunks(&from, &target, left, Some(quit), |read| {
                left = left.saturating_sub(read as u64);
            })?;
        }
    }
    Ok(listing(source, folders)? == before)
}

fn copy_settled(source: &Path, folders: &[PathBuf], to: &Path, quit: &AtomicBool) -> Result<()> {
    for attempt in 0..COPY_TRIES {
        if attempt > 0 && !quit.load(Ordering::Acquire) {
            std::thread::sleep(COPY_RETRY);
        }
        std::fs::create_dir(to)?;
        match copy_files(source, folders, to, quit) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(problem) if problem.kind() == ErrorKind::NotFound => {}
            Err(problem) => return Err(problem),
        }
        std::fs::remove_dir_all(to)?;
    }
    Err(Error::new(
        ErrorKind::WouldBlock,
        "the settings kept changing",
    ))
}

pub fn copy(
    source: &Path,
    destination: &Path,
    id: &str,
    quit: &AtomicBool,
) -> Result<Vec<PathBuf>> {
    let folders = folders(id)?;
    if folders
        .iter()
        .any(|folder| std::fs::symlink_metadata(destination.join(folder)).is_ok())
    {
        return Err(Error::new(
            ErrorKind::AlreadyExists,
            "this profile already has settings for the extension",
        ));
    }
    let present: Vec<PathBuf> = folders
        .into_iter()
        .filter(|folder| is_folder(&source.join(folder)))
        .collect();
    let targets: Vec<PathBuf> = present.iter().map(|f| destination.join(f)).collect();
    if present.is_empty() {
        return Ok(targets);
    }
    let staging = destination.join(format!(".extension-settings-{}", uuid::Uuid::new_v4()));
    let mut moved = 0;
    let copied = copy_settled(source, &present, &staging, quit).and_then(|()| {
        for (n, target) in targets.iter().enumerate() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::rename(staging.join(n.to_string()), target)?;
            moved += 1;
        }
        Ok(())
    });
    if is_folder(&staging) {
        discard(&[staging]);
    }
    if let Err(problem) = copied {
        discard(&targets[..moved]);
        return Err(problem);
    }
    Ok(targets)
}

pub fn discard(copied: &[PathBuf]) {
    for folder in copied {
        if let Err(problem) = std::fs::remove_dir_all(folder) {
            log::warn!("[import] copied extension settings weren't removed: {problem}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    static STAY: AtomicBool = AtomicBool::new(false);

    fn write(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn profiles() -> (tempfile::TempDir, tempfile::TempDir) {
        let source = tempfile::tempdir().unwrap();
        for file in ["CURRENT", "000003.log", "LOCK", "LOG"] {
            write(
                source.path(),
                &format!("Local Extension Settings/{ID}/{file}"),
                file,
            );
        }
        write(
            source.path(),
            &format!("IndexedDB/chrome-extension_{ID}_0.indexeddb.blob/1/00/5"),
            "blob",
        );
        write(
            source.path(),
            "Local Extension Settings/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/CURRENT",
            "another extension",
        );
        (source, tempfile::tempdir().unwrap())
    }

    #[test]
    fn only_the_named_extensions_settings_are_copied() {
        let (source, destination) = profiles();
        let copied = copy(source.path(), destination.path(), ID, &STAY).unwrap();
        let settings = destination.path().join("Local Extension Settings");
        assert_eq!(
            std::fs::read_to_string(settings.join(ID).join("000003.log")).unwrap(),
            "000003.log"
        );
        assert!(!settings.join(ID).join("LOCK").exists());
        assert_eq!(std::fs::read_dir(&settings).unwrap().count(), 1);
        assert_eq!(
            files(destination.path()).unwrap().len(),
            3,
            "two settings files, one blob and no staging folder"
        );
        discard(&copied);
        assert!(files(destination.path()).unwrap().is_empty());
    }

    #[test]
    fn settings_already_here_are_never_replaced() {
        let (source, destination) = profiles();
        let mine = format!("Local Extension Settings/{ID}/CURRENT");
        write(destination.path(), &mine, "mine");
        let refused = copy(source.path(), destination.path(), ID, &STAY).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::AlreadyExists);
        assert_eq!(files(destination.path()).unwrap().len(), 1);
        assert_eq!(
            std::fs::read_to_string(destination.path().join(mine)).unwrap(),
            "mine"
        );
    }

    #[test]
    fn nothing_to_copy_is_fine_and_a_bad_id_is_refused() {
        let (source, destination) = profiles();
        let other = "cccccccccccccccccccccccccccccccc";
        assert!(
            copy(source.path(), destination.path(), other, &STAY)
                .unwrap()
                .is_empty()
        );
        assert!(files(destination.path()).unwrap().is_empty());
        assert!(copy(source.path(), destination.path(), "../Cookies", &STAY).is_err());
    }

    #[test]
    fn linked_files_stay_behind() {
        let (source, destination) = profiles();
        let secret = source.path().join("secret");
        std::fs::write(&secret, "secret").unwrap();
        let link = source
            .path()
            .join(format!("Local Extension Settings/{ID}/000009.ldb"));
        if !crate::link_file(&secret, &link) {
            return;
        }
        copy(source.path(), destination.path(), ID, &STAY).unwrap();
        assert_eq!(files(destination.path()).unwrap().len(), 3);
    }

    #[test]
    fn quitting_stops_the_copy_and_leaves_nothing_behind() {
        let (source, destination) = profiles();
        let quit = AtomicBool::new(true);
        let stopped = copy(source.path(), destination.path(), ID, &quit).unwrap_err();
        assert_eq!(stopped.kind(), ErrorKind::Interrupted);
        assert_eq!(std::fs::read_dir(destination.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_log_may_grow_during_the_copy_but_a_table_may_not() {
        let (source, _destination) = profiles();
        let folder = PathBuf::from("Local Extension Settings").join(ID);
        let folders = [folder.clone()];
        write(
            source.path(),
            &format!("{}/000004.ldb", folder.display()),
            "a",
        );
        let before = listing(source.path(), &folders).unwrap();
        write(
            source.path(),
            &format!("{}/000003.log", folder.display()),
            "a longer log",
        );
        assert_eq!(listing(source.path(), &folders).unwrap(), before);
        write(
            source.path(),
            &format!("{}/000004.ldb", folder.display()),
            "a table still being written",
        );
        assert_ne!(listing(source.path(), &folders).unwrap(), before);
    }

    #[test]
    fn a_folder_that_vanishes_is_tried_again_and_then_given_up() {
        let (source, destination) = profiles();
        let folders = [PathBuf::from("Local Extension Settings/gone")];
        let staging = destination.path().join("staging");
        let refused = copy_settled(source.path(), &folders, &staging, &STAY).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::WouldBlock);
        assert!(!staging.exists());
    }
}
