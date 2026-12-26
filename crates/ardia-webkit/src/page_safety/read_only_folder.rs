use std::os::unix::fs::PermissionsExt as _;

use ardia_fs::beneath::Folder;

pub(super) fn rename(parent: &Folder, name: &str, to: &str) -> std::io::Result<()> {
    let folder = parent.folder_at(name)?.pinned()?;
    let locked = folder.metadata()?.permissions();
    folder.set_permissions(std::fs::Permissions::from_mode(locked.mode() | 0o700))?;
    let renamed = parent.rename(name, to);
    let _ = folder.set_permissions(locked);
    renamed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_only_folder_keeps_its_files_and_mode_whether_or_not_it_moves() {
        for blocked in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let [live, trash] = ["live", "trash"].map(|name| dir.path().join(name));
            std::fs::create_dir(&live).unwrap();
            std::fs::write(live.join("tab"), "history").unwrap();
            if blocked {
                std::fs::create_dir(&trash).unwrap();
                std::fs::write(trash.join("older"), "in the way").unwrap();
            }
            let read_only = std::fs::Permissions::from_mode(0o500);
            std::fs::set_permissions(&live, read_only).unwrap();

            let parent = Folder::open(dir.path()).unwrap();
            let renamed = rename(&parent, "live", "trash");

            assert_eq!(renamed.is_err(), blocked, "{renamed:?}");
            let (kept, left) = if blocked {
                (&live, &trash)
            } else {
                (&trash, &live)
            };
            let mode = std::fs::metadata(kept).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o500, "blocked: {blocked}");
            assert_eq!(
                std::fs::read_to_string(kept.join("tab")).unwrap(),
                "history"
            );
            assert!(!left.join("tab").exists());
            let writable = std::fs::Permissions::from_mode(0o700);
            std::fs::set_permissions(kept, writable).unwrap();
        }
    }
}
