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

// Match the 256 px asset installed by scripts/linux/package.py.
const DEFAULT_ICON: &[u8] = include_bytes!(
    "../../../../engine/chromium/src/chrome/app/theme/chromium/product_logo_256.png"
);
const ARTWORK: &str = "launcher-icon.png";

pub(super) fn reconcile_launcher(dir: &DataDir) -> bool {
    if crate::app_icon_choice::SCRATCH_INSTANCE.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    let home = std::env::home_dir();
    let installed = crate::cli::default_data_dir(home.as_deref(), &|key| std::env::var(key).ok());
    reconcile_in(dir, &installed)
        .inspect_err(|problem| {
            log::warn!("[app-icon] couldn't update the Linux launcher icon: {problem}");
            ardia_telemetry::counts::count("app_icon_save_failures");
        })
        .is_ok()
}

fn reconcile_in(dir: &DataDir, installed: &std::path::Path) -> std::io::Result<()> {
    // Load and save run on different workers. Read the durable choice under
    // the same lock so a delayed startup task cannot publish an older choice.
    static PUBLICATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if !installed.is_absolute() || !crate::cli::same_folder(dir.root(), installed) {
        return Ok(());
    }
    let _guard = super::held(&PUBLICATION);
    if let Some(id) = super::read(dir) {
        update_launcher(dir, installed, &id)?;
    }
    Ok(())
}

fn update_launcher(dir: &DataDir, installed: &std::path::Path, id: &str) -> std::io::Result<()> {
    use std::fs;
    use std::io::{Error, ErrorKind};

    let Some(data) = installed.parent() else {
        return Ok(());
    };
    let theme = data.join("icons/hicolor");
    let apps = theme.join("256x256/apps");
    let icon = apps.join("ardia.png");
    let target = installed.join(ARTWORK);
    let owned = match fs::read_link(&icon) {
        Ok(path) if path == target => true,
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == ErrorKind::InvalidInput => return Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    // Never unlink or overwrite the public entry. Another process can replace
    // it after read_link. Reset only the private PNG behind our stable link.
    let variant = super::VARIANTS
        .iter()
        .find(|v| v.id == id)
        .ok_or_else(|| Error::other("unknown launcher icon"))?;
    let resized;
    let artwork = match variant.artwork {
        None if !owned => return Ok(()),
        None => DEFAULT_ICON,
        Some(bytes) => {
            resized = crate::app_icon_theme::downscale_png(bytes, 256)
                .ok_or_else(|| Error::other("invalid launcher artwork"))?;
            &resized
        }
    };
    if dir
        .read(ARTWORK, 1024 * 1024)
        .map_err(Error::other)?
        .as_deref()
        != Some(artwork)
    {
        dir.write_atomic(ARTWORK, artwork).map_err(Error::other)?;
    }
    if !owned {
        fs::create_dir_all(&apps)?;
        std::os::unix::fs::symlink(target, icon)?;
    }
    fs::File::open(theme)?.set_modified(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    const ICON: &str = "icons/hicolor/256x256/apps/ardia.png";

    fn choose(dir: &DataDir, id: &str) {
        let choice = serde_json::json!({"icon": id});
        dir.write_atomic(super::super::CHOICE_FILE, choice.to_string().as_bytes())
            .unwrap();
    }

    #[test]
    fn launcher_tracks_picks_and_returns_to_the_packaged_default() {
        let data = tempfile::tempdir().unwrap();
        let dir = DataDir::new(data.path().join("ardia-gpui"));
        let icon = data.path().join(ICON);
        update_launcher(&dir, dir.root(), "default").unwrap();
        assert!(!icon.is_symlink());
        update_launcher(&dir, dir.root(), "noir").unwrap();
        let first = fs::read(&icon).unwrap();
        let decoded = image::load_from_memory(&first).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (256, 256));
        update_launcher(&dir, dir.root(), "plum-flat").unwrap();
        assert_ne!(fs::read(&icon).unwrap(), first);
        update_launcher(&dir, dir.root(), "default").unwrap();
        assert_eq!(fs::read(icon).unwrap(), DEFAULT_ICON);
    }

    #[test]
    fn preserves_user_icons_and_ignores_other_profiles() {
        let data = tempfile::tempdir().unwrap();
        let dir = DataDir::new(data.path().join("ardia-gpui"));
        let icon = data.path().join(ICON);
        choose(&dir, "plum");
        reconcile_in(&dir, &data.path().join("other")).unwrap();
        assert!(!icon.exists());
        fs::create_dir_all(icon.parent().unwrap()).unwrap();
        fs::write(&icon, b"custom").unwrap();
        reconcile_in(&dir, dir.root()).unwrap();
        assert_eq!(fs::read(&icon).unwrap(), b"custom");
        fs::remove_file(&icon).unwrap();
        symlink("my-icon.png", &icon).unwrap();
        reconcile_in(&dir, dir.root()).unwrap();
        assert_eq!(fs::read_link(icon).unwrap(), PathBuf::from("my-icon.png"));
    }

    #[test]
    fn replacement_between_inspection_and_reset_survives() {
        for link in [false, true] {
            let data = tempfile::tempdir().unwrap();
            let dir = DataDir::new(data.path().join("ardia-gpui"));
            let icon = data.path().join(ICON);
            update_launcher(&dir, dir.root(), "noir").unwrap();
            let (reached, resume) = ardia_state::persistence::pause_next_rename_in(dir.root());
            let reset = std::thread::spawn(move || update_launcher(&dir, dir.root(), "default"));
            reached.recv_timeout(Duration::from_secs(10)).unwrap();
            let replacement = data.path().join("replacement");
            if link {
                symlink("custom.png", &replacement).unwrap();
            } else {
                fs::write(&replacement, b"custom").unwrap();
            }
            fs::rename(replacement, &icon).unwrap();
            resume.send(()).unwrap();
            reset.join().unwrap().unwrap();
            if link {
                assert_eq!(fs::read_link(icon).unwrap(), PathBuf::from("custom.png"));
            } else {
                assert_eq!(fs::read(icon).unwrap(), b"custom");
            }
        }
    }

    #[test]
    fn aliased_profile_retries_failed_publication_in_the_desktop_theme() {
        let data = tempfile::tempdir().unwrap();
        let installed = data.path().join("ardia-gpui");
        fs::create_dir(&installed).unwrap();
        let other = tempfile::tempdir().unwrap();
        let alias = other.path().join("ardia-gpui");
        symlink(&installed, &alias).unwrap();
        let dir = DataDir::new(alias);
        choose(&dir, "plum");
        let blocked = data.path().join("icons");
        fs::write(&blocked, b"blocked").unwrap();
        assert!(reconcile_in(&dir, &installed).is_err());
        fs::remove_file(blocked).unwrap();
        reconcile_in(&dir, &installed).unwrap();
        let icon = data.path().join(ICON);
        assert_eq!(fs::read_link(&icon).unwrap(), installed.join(ARTWORK));
        assert!(!other.path().join("icons").exists());
        choose(&dir, "default");
        reconcile_in(&dir, &installed).unwrap();
        assert_eq!(fs::read(icon).unwrap(), DEFAULT_ICON);
    }
}
