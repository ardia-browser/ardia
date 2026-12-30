use crate::plugins::beneath::Folder;
use crate::plugins::os_fs::unique_tag;
use sha2::{Digest, Sha256};
use std::path::Path;

const IMAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/launcher.exe"));

fn matches(folder: &Folder, file: &str, name: &str) -> bool {
    let Ok(Some(bytes)) = folder.read_bounded(file, 1024 * 1024) else {
        return false;
    };
    let receipt = format!(".{name}.launcher");
    folder
        .read_bounded(&receipt, 32)
        .is_ok_and(|saved| saved.as_deref() == Some(&Sha256::digest(bytes)[..]))
}

pub fn owned(bin: &Path, name: &str) -> bool {
    Folder::open(bin).is_ok_and(|folder| matches(&folder, &format!("{name}.exe"), name))
}

fn remove(bin: &Path, name: &str) -> bool {
    let Ok(folder) = Folder::open(bin) else {
        return false;
    };
    let file = format!("{name}.exe");
    if !matches(&folder, &file, name) {
        return true;
    }
    let claimed = format!(".{name}.{}.old", unique_tag());
    if folder.move_entry(&file, &folder, &claimed, false).is_err() {
        return false;
    }
    if !matches(&folder, &claimed, name) {
        let _ = folder.move_entry(&claimed, &folder, &file, false);
        return false;
    }
    folder.remove(&claimed);
    folder.remove(&format!(".{name}.launcher"));
    true
}

pub fn sync_companion(bin: &Path, name: &str, target: Option<&[u8]>) -> bool {
    if !target.is_some_and(|path| path.to_ascii_lowercase().ends_with(b".exe")) {
        return remove(bin, name);
    }
    let Ok(folder) = Folder::open(bin) else {
        return false;
    };
    let file = format!("{name}.exe");
    if matches(&folder, &file, name) {
        return true;
    }
    let receipt = format!(".{name}.launcher");
    let digest = Sha256::digest(IMAGE);
    let recorded = folder.read_bounded(&receipt, 32);
    if !matches!(recorded, Ok(Some(ref saved)) if saved[..] == digest[..])
        && folder.write_atomic(&receipt, &digest, false).is_err()
    {
        return false;
    }
    folder.write_atomic(&file, IMAGE, false).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_the_program_beside_the_batch_file_revokes_ownership() {
        let scratch = crate::test_folders::tempdir().unwrap();
        let bin = std::fs::canonicalize(scratch.path()).unwrap();
        let exe = bin.join("kit.exe");
        let publish = || sync_companion(&bin, "kit", Some(b"bin/kit.exe"));
        assert!(publish());
        assert!(owned(&bin, "kit"));
        std::fs::write(&exe, b"another installer").unwrap();
        assert!(!owned(&bin, "kit"));
        assert!(!publish());
        assert!(sync_companion(&bin, "kit", None));
        assert_eq!(std::fs::read(&exe).unwrap(), b"another installer");
    }
}
