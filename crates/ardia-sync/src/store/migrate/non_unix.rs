use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use super::unread_kept_parts;
use crate::store::durable::Durable;

pub(super) fn unread_kept(fs: &dyn Durable, data_dir: &Path) -> io::Result<()> {
    let mut copies = BTreeSet::new();
    for path in unread_kept_parts(fs, data_dir)? {
        let linked = path
            .parent()
            .and_then(|copy| std::fs::symlink_metadata(copy).ok())
            .is_none_or(|meta| !meta.file_type().is_dir());
        if linked {
            continue;
        }
        fs.remove(&path)?;
        copies.extend(path.parent().map(Path::to_path_buf));
    }
    for copy in &copies {
        fs.fsync_dir(copy)?;
    }
    Ok(())
}
