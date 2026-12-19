use std::path::PathBuf;
use std::sync::Arc;

use ardia_state::persistence::DataDir;

use super::PreparedIcon;

pub(super) fn prepare(
    image: Arc<image::RgbaImage>,
    _dir: Option<&DataDir>,
    _id: &str,
) -> PreparedIcon {
    PreparedIcon {
        image,
        taskbar: None,
        taskbar_failed: false,
    }
}

pub(super) fn show_on_taskbar(_file: Option<PathBuf>) {}

// The packaged desktop entry uses Icon=ardia. Override just that theme asset,
// keeping the user's launch command and the distributor's desktop file intact.
pub(super) fn save_launcher_icon(dir: &DataDir, id: &str) {
    if crate::app_icon_choice::SCRATCH_INSTANCE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Err(problem) = update_launcher(dir, id) {
        log::warn!("[app-icon] couldn't update the Linux launcher icon: {problem}");
    }
}

fn update_launcher(dir: &DataDir, id: &str) -> std::io::Result<()> {
    use std::fs;
    use std::io::{Error, ErrorKind};

    let root = dir.root();
    if !root.is_absolute() || !root.ends_with("ardia-gpui") {
        return Ok(());
    }
    let Some(data) = root.parent() else {
        return Ok(());
    };
    let theme = data.join("icons/hicolor");
    let icon = theme.join("256x256/apps/ardia.png");
    const ARTWORK: &str = "launcher-icon.png";
    let target = root.join(ARTWORK);
    // Only replace our own artwork. An existing user icon takes precedence.
    let owned = match fs::read_link(&icon) {
        Ok(path) if path == target => true,
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == ErrorKind::InvalidInput => return Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    if id == "default" {
        if !owned {
            return Ok(());
        }
        fs::remove_file(&icon)?;
        dir.remove(ARTWORK).map_err(Error::other)?;
    } else {
        let artwork = super::VARIANTS
            .iter()
            .find(|v| v.id == id)
            .and_then(|v| v.artwork)
            .and_then(|bytes| crate::app_icon_theme::downscale_png(bytes, 256))
            .ok_or_else(|| Error::other("missing launcher artwork"))?;
        dir.write_atomic(ARTWORK, &artwork).map_err(Error::other)?;
        if !owned {
            fs::create_dir_all(theme.join("256x256/apps"))?;
            std::os::unix::fs::symlink(target, icon)?;
        }
    }
    // Icon theme implementations use the top-level directory mtime for invalidation.
    fs::File::open(theme)?.set_modified(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn launcher_tracks_picks_and_returns_to_the_packaged_default() {
        let data = tempfile::tempdir().unwrap();
        let dir = DataDir::new(data.path().join("ardia-gpui"));
        let icon = data.path().join("icons/hicolor/256x256/apps/ardia.png");
        update_launcher(&dir, "noir").unwrap();
        let first = fs::read(&icon).unwrap();
        let decoded = image::load_from_memory(&first).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (256, 256));
        update_launcher(&dir, "plum-flat").unwrap();
        assert_ne!(fs::read(&icon).unwrap(), first);
        update_launcher(&dir, "default").unwrap();
        assert!(!dir.root().join("launcher-icon.png").exists());
        assert!(!icon.is_symlink());
        assert!(!icon.exists());
    }

    #[test]
    fn preserves_user_icons_and_ignores_other_profiles() {
        let data = tempfile::tempdir().unwrap();
        let dir = DataDir::new(data.path().join("ardia-gpui"));
        let icon = data.path().join("icons/hicolor/256x256/apps/ardia.png");
        update_launcher(&DataDir::new(data.path().join("scratch")), "plum").unwrap();
        assert!(!icon.exists());
        fs::create_dir_all(icon.parent().unwrap()).unwrap();
        fs::write(&icon, b"custom").unwrap();
        update_launcher(&dir, "plum").unwrap();
        update_launcher(&dir, "default").unwrap();
        assert_eq!(fs::read(&icon).unwrap(), b"custom");
        fs::remove_file(&icon).unwrap();
        std::os::unix::fs::symlink("my-icon.png", &icon).unwrap();
        update_launcher(&dir, "noir").unwrap();
        update_launcher(&dir, "default").unwrap();
        assert_eq!(fs::read_link(icon).unwrap(), PathBuf::from("my-icon.png"));
    }
}
