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

const DEFAULT_ICON: &[u8] = include_bytes!(
    "../../../../engine/chromium/src/chrome/app/theme/chromium/product_logo_256.png"
);
const ARTWORK: &str = "launcher-icon.png";

#[derive(Default)]
pub(super) struct Publisher {
    active: bool,
    pending: Option<(DataDir, String)>,
}

pub(super) fn queue_launcher(writes: &Arc<super::Writes>, dir: &DataDir, id: &str) {
    if crate::app_icon_choice::SCRATCH_INSTANCE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let mut state = super::held(&writes.publisher);
    state.pending = Some((dir.clone(), id.to_owned()));
    if state.active {
        return;
    }
    state.active = true;
    let scope = super::ControlScope::current();
    let worker = Arc::clone(writes);
    if let Err(error) =
        crate::counted::thread_under("ardia-launcher-icon", crate::counted::token(), move || {
            scope.run(|| publish_pending(&worker))
        })
    {
        state.active = false;
        state.pending = None;
        log::warn!("[app-icon] couldn't start launcher update: {error}");
    }
}

fn publish_pending(writes: &super::Writes) {
    let env = |key: &str| std::env::var(key).ok();
    let home = crate::cli::unix::home(&env);
    let installed = crate::cli::default_data_dir(home.as_deref(), &env);
    let flatpak = env("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").is_file();
    loop {
        let (dir, id) = {
            let mut state = super::held(&writes.publisher);
            let Some(id) = state.pending.take() else {
                state.active = false;
                return;
            };
            id
        };
        if !dir.fence().is_closed()
            && let Err(error) = publish(&dir, &installed, &id, flatpak)
        {
            log::warn!("[app-icon] couldn't update launcher, retrying on next launch: {error}");
            ardia_telemetry::counts::count("app_icon_save_failures");
        }
    }
}

const LAUNCHER: &str = "launcher.desktop";
const DESKTOP_ENTRY: &str = "applications/ardia.desktop";

fn publish(dir: &DataDir, installed: &Path, id: &str, flatpak: bool) -> std::io::Result<()> {
    if !installed.is_absolute() || !crate::cli::same_folder(dir.root(), installed) {
        return Ok(());
    }
    if flatpak {
        return write_artwork(dir, ARTWORK, id);
    }
    let search = std::env::var_os("XDG_DATA_DIRS")
        .filter(|paths| !paths.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for path in std::env::split_paths(&search).filter(|path| path.is_absolute()) {
        match std::fs::read_to_string(path.join(DESKTOP_ENTRY)) {
            Ok(template) => {
                if publish_launcher(dir, installed, id, &template)? {
                    refresh_kde();
                }
                return Ok(());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn publish_launcher(
    dir: &DataDir,
    installed: &Path,
    id: &str,
    template: &str,
) -> std::io::Result<bool> {
    use std::fs;
    use std::io::{Error, ErrorKind};

    let Some(data) = installed.parent() else {
        return Ok(false);
    };
    let entry = data.join(DESKTOP_ENTRY);
    let target = installed.join(LAUNCHER);
    let owned = match fs::read_link(&entry) {
        Ok(path) if path == target => true,
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == ErrorKind::InvalidInput => return Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    if !owned && id == "default" && !dir.exists(LAUNCHER) {
        return Ok(false);
    }
    if fs::symlink_metadata(data.join("icons/hicolor/256x256/apps/ardia.png")).is_ok() {
        return Ok(false);
    }
    let Some((before, after)) = template.split_once("\nIcon=ardia\n") else {
        return Ok(false);
    };
    if !before.starts_with("[Desktop Entry]\n") || before.contains("\n[") {
        return Ok(false);
    }
    let artwork = format!("launcher-icon-{id}.png");
    let icon = installed.join(&artwork);
    let icon = icon
        .to_str()
        .filter(|path| !path.chars().any(char::is_control))
        .ok_or_else(|| Error::other("launcher icon path cannot be represented in a desktop entry"))?
        .replace('\\', "\\\\");
    let updated = format!("{before}\nIcon={icon}\n{after}");
    write_artwork(dir, &artwork, id)?;
    let unchanged = dir
        .read(LAUNCHER, 64 * 1024)
        .map_err(Error::other)?
        .as_deref()
        == Some(updated.as_bytes());
    if unchanged && (owned || id == "default") {
        return Ok(false);
    }
    if !unchanged {
        dir.write_atomic(LAUNCHER, updated.as_bytes())
            .map_err(Error::other)?;
    }
    if !owned && id == "default" {
        return Ok(false);
    }
    let apps = data.join("applications");
    if !owned {
        fs::create_dir_all(&apps)?;
        std::os::unix::fs::symlink(target, &entry)?;
    }
    touch_launcher_path(&entry)?;
    touch_launcher_path(&apps)?;
    Ok(true)
}

fn touch_launcher_path(path: &Path) -> std::io::Result<()> {
    let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())?;
    if unsafe {
        libc::utimensat(
            libc::AT_FDCWD,
            path.as_ptr(),
            std::ptr::null(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn refresh_kde() {
    let kde = std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|value| value.split(':').any(|name| name == "KDE"));
    if kde
        && let Err(error) = std::process::Command::new("kbuildsycoca6")
            .arg("--noincremental")
            .stdout(std::process::Stdio::null())
            .status()
    {
        log::warn!("[app-icon] couldn't refresh KDE launcher entries: {error}");
    }
}

fn write_artwork(dir: &DataDir, filename: &str, id: &str) -> std::io::Result<()> {
    use std::io::Error;
    let variant = super::VARIANTS
        .iter()
        .find(|v| v.id == id)
        .ok_or_else(|| Error::other("unknown launcher icon"))?;
    let resized;
    let artwork = match variant.artwork {
        None => DEFAULT_ICON,
        Some(bytes) => {
            resized = crate::app_icon_theme::downscale_png(bytes, 256)
                .ok_or_else(|| Error::other("invalid launcher artwork"))?;
            &resized
        }
    };
    if dir
        .read(filename, 1024 * 1024)
        .map_err(Error::other)?
        .as_deref()
        != Some(artwork)
    {
        dir.write_atomic(filename, artwork).map_err(Error::other)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{CHOICE_FILE, STORE, load, loaded_by, read, save, saved_by};
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::time::{Duration, Instant};

    const ICON: &str = "icons/hicolor/256x256/apps/ardia.png";
    const TEMPLATE: &str = "[Desktop Entry]\nName=Ardia\nExec=ardia %U\nIcon=ardia\n\n[Desktop Action Example]\nIcon=ardia\n";

    fn publish_test(dir: &DataDir, installed: &Path, id: &str) -> std::io::Result<bool> {
        if !crate::cli::same_folder(dir.root(), installed) {
            return Ok(false);
        }
        publish_launcher(dir, installed, id, TEMPLATE)
    }

    fn current_artwork(entry: &Path) -> Vec<u8> {
        let entry = fs::read_to_string(entry).unwrap();
        let icon = entry
            .lines()
            .find_map(|line| line.strip_prefix("Icon="))
            .unwrap();
        fs::read(icon).unwrap()
    }

    fn run_launcher_test(case: &str) {
        let data = tempfile::tempdir().unwrap();
        let system = data.path().join("system");
        fs::create_dir_all(system.join("applications")).unwrap();
        fs::write(system.join(DESKTOP_ENTRY), TEMPLATE).unwrap();
        let (_, module) = module_path!().split_once("::").unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("{module}::{case}")])
            .env("XDG_DATA_HOME", data.path())
            .env("XDG_DATA_DIRS", system)
            .env_remove("XDG_CURRENT_DESKTOP")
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
    fn stalled_launcher_does_not_hold_up_durable_saves() {
        run_launcher_test("stalled_launcher_child");
    }

    #[test]
    fn restart_restores_default_for_unusable_saved_choices() {
        run_launcher_test("restart_launcher_child");
    }

    #[test]
    fn restart_launcher_child() {
        let Some(root) = std::env::var_os("ARDIA_TEST_LAUNCHER_ROOT").map(PathBuf::from) else {
            return;
        };
        let dir = DataDir::new(root.join("ardia-gpui"));
        let icon = root.join(DESKTOP_ENTRY);
        for saved in [None, Some("broken"), Some(r#"{"icon":"unknown"}"#)] {
            let _scope = crate::control_scope::ControlScope::isolated();
            publish_test(&dir, dir.root(), "noir").unwrap();
            assert_ne!(current_artwork(&icon), DEFAULT_ICON);
            if let Some(saved) = saved {
                dir.write_atomic(CHOICE_FILE, saved.as_bytes()).unwrap();
            }

            let deadline = Instant::now() + Duration::from_secs(10);
            load(Some(dir.clone()), |_| {});
            assert!(loaded_by(deadline));
            while STORE.with(|store| super::super::held(&store.writes.publisher).active) {
                assert!(Instant::now() < deadline, "{saved:?}");
                std::thread::yield_now();
            }

            assert!(
                current_artwork(&icon) == DEFAULT_ICON,
                "launcher did not reset for {saved:?}"
            );
        }
    }

    #[test]
    fn stalled_launcher_child() {
        let Some(root) = std::env::var_os("ARDIA_TEST_LAUNCHER_ROOT") else {
            return;
        };
        let _scope = crate::control_scope::ControlScope::isolated();
        let dir = DataDir::new(PathBuf::from(root).join("ardia-gpui"));
        dir.write_atomic(CHOICE_FILE, br#"{"icon":"plum"}"#)
            .unwrap();
        let (reached, resume) = ardia_state::persistence::pause_next_rename_in(dir.root());
        load(Some(dir.clone()), |_| {});
        reached.recv_timeout(Duration::from_secs(10)).unwrap();
        save("noir");
        let result = saved_by(std::time::Instant::now() + Duration::from_secs(5));
        resume.send(()).unwrap();
        assert_eq!(result, ardia_state::settled::Settled::DONE);
        assert_eq!(read(&dir).unwrap().as_deref(), Some("noir"));
    }

    #[test]
    fn missing_choice_is_optional_but_invalid_or_unreadable_choices_fail() {
        let data = tempfile::tempdir().unwrap();
        let dir = DataDir::new(data.path());
        assert!(read(&dir).unwrap().is_none());
        let path = dir.root().join(CHOICE_FILE);
        fs::write(&path, b"broken").unwrap();
        assert!(read(&dir).is_err());
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(read(&dir).is_err());
    }

    #[test]
    fn flatpak_updates_only_private_artwork() {
        let app = tempfile::tempdir().unwrap();
        let dir = DataDir::new(app.path().join("ardia-gpui"));
        let apply = |id| publish(&dir, dir.root(), id, true).unwrap();
        apply("noir");
        let icon = dir.root().join(ARTWORK);
        assert_ne!(fs::read(&icon).unwrap(), DEFAULT_ICON);
        apply("default");
        assert_eq!(fs::read(icon).unwrap(), DEFAULT_ICON);
        assert!(!app.path().join("icons").exists());
    }

    #[test]
    fn shutdown_fences_a_paused_publisher_before_the_next_owner_writes() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let data = tempfile::tempdir().unwrap();
        let dir = DataDir::new(data.path());
        let (store, _) = ardia_state::BrowserStore::open(dir, Default::default()).unwrap();
        let dir = store.data_dir().unwrap().clone();
        let (reached, resume) = ardia_state::persistence::pause_next_rename_in(dir.root());
        let old = std::thread::spawn(move || write_artwork(&dir, ARTWORK, "noir"));
        reached.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(store.close_files_by(std::time::Instant::now() + Duration::from_secs(5)));
        write_artwork(&DataDir::new(data.path()), ARTWORK, "default").unwrap();
        resume.send(()).unwrap();
        assert!(old.join().unwrap().is_err());
        assert_eq!(fs::read(data.path().join(ARTWORK)).unwrap(), DEFAULT_ICON);
    }

    #[test]
    fn launcher_tracks_picks_and_returns_to_the_packaged_default() {
        let data = tempfile::tempdir().unwrap();
        let dir = DataDir::new(data.path().join("ardia-gpui"));
        let icon = data.path().join(DESKTOP_ENTRY);
        publish_test(&dir, dir.root(), "default").unwrap();
        assert!(!icon.is_symlink());
        publish_test(&dir, dir.root(), "noir").unwrap();
        let first = current_artwork(&icon);
        let decoded = image::load_from_memory(&first).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (256, 256));
        publish_test(&dir, dir.root(), "plum-flat").unwrap();
        assert_ne!(current_artwork(&icon), first);
        publish_test(&dir, dir.root(), "default").unwrap();
        assert_eq!(current_artwork(&icon), DEFAULT_ICON);
        let entry = fs::read_to_string(icon).unwrap();
        assert!(entry.contains("Exec=ardia %U"));
        assert!(entry.ends_with("[Desktop Action Example]\nIcon=ardia\n"));
    }

    #[test]
    fn preserves_user_icons_and_ignores_other_profiles() {
        let data = tempfile::tempdir().unwrap();
        let dir = DataDir::new(data.path().join("ardia-gpui"));
        let icon = data.path().join(DESKTOP_ENTRY);
        publish_test(&dir, &data.path().join("other"), "plum").unwrap();
        assert!(!icon.exists());
        fs::create_dir_all(icon.parent().unwrap()).unwrap();
        fs::write(&icon, b"custom").unwrap();
        publish_test(&dir, dir.root(), "plum").unwrap();
        assert_eq!(fs::read(&icon).unwrap(), b"custom");
        fs::remove_file(&icon).unwrap();
        symlink("my-icon.png", &icon).unwrap();
        publish_test(&dir, dir.root(), "plum").unwrap();
        assert_eq!(fs::read_link(&icon).unwrap(), PathBuf::from("my-icon.png"));
        fs::remove_file(&icon).unwrap();
        let custom = data.path().join(ICON);
        fs::create_dir_all(custom.parent().unwrap()).unwrap();
        fs::write(&custom, b"custom icon").unwrap();
        assert!(!publish_test(&dir, dir.root(), "noir").unwrap());
        assert!(!icon.exists());
        assert_eq!(fs::read(custom).unwrap(), b"custom icon");
    }

    #[test]
    fn replacement_between_inspection_and_reset_survives() {
        for link in [false, true] {
            let data = tempfile::tempdir().unwrap();
            let dir = DataDir::new(data.path().join("ardia-gpui"));
            let icon = data.path().join(DESKTOP_ENTRY);
            publish_test(&dir, dir.root(), "noir").unwrap();
            let (reached, resume) = ardia_state::persistence::pause_next_rename_in(dir.root());
            let reset = std::thread::spawn(move || publish_test(&dir, dir.root(), "default"));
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
        let blocked = data.path().join("applications");
        fs::write(&blocked, b"blocked").unwrap();
        assert!(publish_test(&dir, &installed, "plum").is_err());
        fs::remove_file(blocked).unwrap();
        publish_test(&dir, &installed, "plum").unwrap();
        let icon = data.path().join(DESKTOP_ENTRY);
        assert_eq!(fs::read_link(&icon).unwrap(), installed.join(LAUNCHER));
        assert!(!other.path().join("applications").exists());
        publish_test(&dir, &installed, "default").unwrap();
        assert_eq!(current_artwork(&icon), DEFAULT_ICON);
    }
}
