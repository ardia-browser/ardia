use std::path::{Path, PathBuf};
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

pub(super) fn publish_saved_choice(dir: &DataDir) -> bool {
    match super::read(dir) {
        Ok(Some(id)) => queue_launcher(dir, &id),
        Ok(None) => {}
        Err(error) => {
            log::warn!("[app-icon] couldn't reread saved choice: {error}");
            ardia_telemetry::counts::count("app_icon_save_failures");
            return false;
        }
    }
    true
}

// Theme I/O can stall independently of profile storage. Keep only the latest
// pending selection and let shutdown wait solely for the durable preference.
struct Publisher {
    active: bool,
    pending: Option<(DataDir, String)>,
}

static PUBLISHER: std::sync::Mutex<Publisher> = std::sync::Mutex::new(Publisher {
    active: false,
    pending: None,
});

pub(super) fn queue_launcher(dir: &DataDir, id: &str) {
    if crate::app_icon_choice::SCRATCH_INSTANCE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let mut state = super::held(&PUBLISHER);
    state.pending = Some((dir.clone(), id.to_owned()));
    if state.active {
        return;
    }
    state.active = true;
    if let Err(error) = crate::counted::thread_under(
        "ardia-launcher-icon",
        crate::counted::token(),
        publish_pending,
    ) {
        state.active = false;
        log::warn!("[app-icon] couldn't start launcher update: {error}");
    }
}

fn publish_pending() {
    loop {
        let (dir, id) = {
            let mut state = super::held(&PUBLISHER);
            let Some(next) = state.pending.take() else {
                state.active = false;
                return;
            };
            next
        };
        let home = std::env::home_dir();
        let installed =
            crate::cli::default_data_dir(home.as_deref(), &|key| std::env::var(key).ok());
        let flatpak = std::env::var("FLATPAK_ID").ok();
        let host = std::env::var_os("HOST_XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| home.map(|path| path.join(".local/share")));
        if let Err(error) = publish(&dir, &installed, &id, flatpak.as_deref(), host.as_deref()) {
            log::warn!("[app-icon] couldn't update launcher, retrying on next launch: {error}");
            ardia_telemetry::counts::count("app_icon_save_failures");
        }
    }
}

fn publish(
    dir: &DataDir,
    installed: &Path,
    id: &str,
    flatpak: Option<&str>,
    host: Option<&Path>,
) -> std::io::Result<()> {
    use std::fs;
    use std::io::{Error, ErrorKind};

    if !installed.is_absolute() || !crate::cli::same_folder(dir.root(), installed) {
        return Ok(());
    }
    let sandbox = ardia_ui::window::sandbox_app_id(flatpak);
    let data = if sandbox.is_some() {
        host
    } else {
        installed.parent()
    }
    .filter(|path| path.is_absolute())
    .ok_or_else(|| Error::other("missing desktop data directory"))?;
    let theme = data.join("icons/hicolor");
    let apps = theme.join("256x256/apps");
    let icon = apps.join(format!("{}.png", ardia_ui::window::main_app_id(sandbox)));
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
    fs::File::open(if sandbox.is_some() { apps } else { theme })?
        .set_modified(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    const ICON: &str = "icons/hicolor/256x256/apps/ardia.png";

    fn update_launcher(dir: &DataDir, installed: &Path, id: &str) -> std::io::Result<()> {
        publish(dir, installed, id, None, None)
    }

    fn reconcile_in(dir: &DataDir, installed: &Path) -> std::io::Result<()> {
        if let Some(id) = super::super::read(dir)? {
            update_launcher(dir, installed, &id)?;
        }
        Ok(())
    }

    #[test]
    fn stalled_launcher_does_not_hold_up_durable_saves() {
        // Isolate XDG settings and the publisher from concurrent tests.
        let data = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "app_icon_choice::platform::backend::tests::stalled_launcher_child",
            ])
            .env("XDG_DATA_HOME", data.path())
            .env("ARDIA_TEST_LAUNCHER_ROOT", data.path())
            .env_remove("FLATPAK_ID")
            .output()
            .unwrap();
        let report = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && report.contains("1 passed"),
            "{report} {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    #[test]
    fn stalled_launcher_child() {
        let Some(root) = std::env::var_os("ARDIA_TEST_LAUNCHER_ROOT") else {
            return;
        };
        let _scope = crate::control_scope::ControlScope::isolated();
        let dir = DataDir::new(PathBuf::from(root).join("ardia-gpui"));
        choose(&dir, "plum");
        let (reached, resume) = ardia_state::persistence::pause_next_rename_in(dir.root());
        super::super::load(Some(dir.root().to_owned()), |_| {});
        reached.recv_timeout(Duration::from_secs(10)).unwrap();
        super::super::save("noir");
        let result = super::super::saved_by(std::time::Instant::now() + Duration::from_secs(5));
        resume.send(()).unwrap();
        assert_eq!(result, ardia_state::settled::Settled::DONE);
        assert_eq!(super::super::read(&dir).unwrap().as_deref(), Some("noir"));
    }

    #[test]
    fn missing_choice_is_optional_but_invalid_or_unreadable_choices_fail() {
        let data = tempfile::tempdir().unwrap();
        let dir = DataDir::new(data.path());
        assert!(publish_saved_choice(&dir));
        let path = dir.root().join(super::super::CHOICE_FILE);
        fs::write(&path, b"broken").unwrap();
        assert!(!publish_saved_choice(&dir));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(!publish_saved_choice(&dir));
    }

    #[test]
    fn flatpak_publishes_its_exported_name_only_in_the_host_theme() {
        let host = tempfile::tempdir().unwrap();
        let app = tempfile::tempdir().unwrap();
        let dir = DataDir::new(app.path().join("ardia-gpui"));
        let flatpak = Some("dev.ardia.Ardia");
        assert!(publish(&dir, dir.root(), "noir", flatpak, None).is_err());
        let apply = |id| publish(&dir, dir.root(), id, flatpak, Some(host.path())).unwrap();
        apply("noir");
        let icon = host
            .path()
            .join("icons/hicolor/256x256/apps/dev.ardia.Ardia.png");
        assert_eq!(fs::read_link(&icon).unwrap(), dir.root().join(ARTWORK));
        assert_ne!(fs::read(&icon).unwrap(), DEFAULT_ICON);
        assert!(!host.path().join(ICON).exists());
        assert!(!app.path().join("icons").exists());
        apply("default");
        assert_eq!(fs::read(icon).unwrap(), DEFAULT_ICON);
    }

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
