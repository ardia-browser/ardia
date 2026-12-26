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
