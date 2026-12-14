use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::LoginItem;
#[cfg(target_os = "linux")]
use super::is_login_item_isolated;

static LINUX_AUTOSTART_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) const LINUX_AUTOSTART_FILE: &str = "ardia.desktop";
const MAX_DESKTOP_ENTRY_BYTES: u64 = 64 * 1024;
const LINUX_EXEC_RESERVED: &str = " \t\n\"'\\><~|&;$*?#()`=";
const LINUX_EXEC_QUOTED_ESCAPES: &str = "\"`$\\";

fn is_posix_absolute(path: &OsStr) -> bool {
    path.as_encoded_bytes().starts_with(b"/")
}

pub(super) fn linux_autostart_dir(
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Option<PathBuf> {
    if let Some(config) = xdg_config_home.filter(|dir| !dir.is_empty() && is_posix_absolute(dir)) {
        return Some(PathBuf::from(config).join("autostart"));
    }
    let home = home.filter(|dir| !dir.is_empty() && is_posix_absolute(dir))?;
    Some(PathBuf::from(home).join(".config").join("autostart"))
}

pub(super) fn linux_escape_exec(path: &str) -> Option<String> {
    if path.is_empty()
        || !path.starts_with('/')
        || path.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
    {
        return None;
    }
    let mut argument = String::with_capacity(path.len());
    for ch in path.chars() {
        if ch == '%' {
            argument.push_str("%%");
        } else {
            argument.push(ch);
        }
    }
    if !path.chars().any(|ch| LINUX_EXEC_RESERVED.contains(ch)) {
        return Some(argument);
    }
    let mut quoted = String::with_capacity(argument.len() + 2);
    quoted.push('"');
    for ch in argument.chars() {
        if LINUX_EXEC_QUOTED_ESCAPES.contains(ch) {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    let mut escaped = String::with_capacity(quoted.len());
    for ch in quoted.chars() {
        if ch == '\\' {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    Some(escaped)
}

pub(super) fn linux_autostart_entry(exe: &Path) -> Option<String> {
    let raw = exe.to_str()?;
    let exec = linux_escape_exec(raw)?;
    Some(format!(
        "[Desktop Entry]\nType=Application\nName=Ardia\nExec={exec}\nIcon=ardia\nTerminal=false\nStartupNotify=false\nX-GNOME-Autostart-enabled=true\n"
    ))
}

pub(super) fn linux_autostart_enabled(text: &str) -> bool {
    if text.len() as u64 > MAX_DESKTOP_ENTRY_BYTES || text.contains('\0') {
        return false;
    }
    let mut seen_entry = false;
    let mut in_entry = false;
    let mut is_application = false;
    let mut has_exec = false;
    let mut hidden = false;
    let mut gnome_disabled = false;
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let content = line.trim_matches([' ', '\t']);
        if content.is_empty() || content.starts_with('#') {
            continue;
        }
        if content.starts_with('[') {
            if !content.ends_with(']') {
                return false;
            }
            let group = &content[1..content.len() - 1];
            let entry = group == "Desktop Entry";
            if entry && seen_entry {
                return false;
            }
            in_entry = entry;
            seen_entry |= entry;
            continue;
        }
        if !in_entry {
            if !seen_entry {
                return false;
            }
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            return false;
        };
        let key = raw_key.trim_matches([' ', '\t']);
        if key.is_empty() || key.contains('[') {
            continue;
        }
        let value = raw_value.trim_matches([' ', '\t']);
        match key {
            "Type" => is_application = value == "Application",
            "Exec" => {
                has_exec =
                    !value.is_empty() && !value.bytes().any(|byte| byte < 0x20 || byte == 0x7f);
            }
            "Hidden" => hidden = value.eq_ignore_ascii_case("true"),
            "X-GNOME-Autostart-enabled" => gnome_disabled = value.eq_ignore_ascii_case("false"),
            _ => {}
        }
    }
    seen_entry && is_application && has_exec && !hidden && !gnome_disabled
}

fn read_desktop_entry(path: &Path) -> Option<String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_DESKTOP_ENTRY_BYTES {
        return None;
    }
    let mut buf = Vec::new();
    file.take(MAX_DESKTOP_ENTRY_BYTES + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() as u64 > MAX_DESKTOP_ENTRY_BYTES {
        return None;
    }
    String::from_utf8(buf).ok()
}

pub(super) fn linux_login_item_in(autostart_dir: &Path) -> LoginItem {
    let path = autostart_dir.join(LINUX_AUTOSTART_FILE);
    match read_desktop_entry(&path) {
        Some(text) if linux_autostart_enabled(&text) => LoginItem::Enabled,
        _ => LoginItem::NotRegistered,
    }
}

fn create_temp_autostart_file(autostart_dir: &Path) -> Option<(PathBuf, File)> {
    let pid = std::process::id();
    for _ in 0..16 {
        let seq = LINUX_AUTOSTART_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = autostart_dir.join(format!(".{LINUX_AUTOSTART_FILE}.{pid}.{seq}.tmp"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o644).custom_flags(libc::O_NOFOLLOW);
        }
        match options.open(&path) {
            Ok(file) => return Some((path, file)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => {
                log::warn!("open-at-login: couldn't create staging desktop entry: {err}");
                return None;
            }
        }
    }
    log::warn!("open-at-login: couldn't allocate a unique staging desktop entry");
    None
}

pub(super) fn linux_set_open_at_login_in(autostart_dir: &Path, exe: &Path, on: bool) -> bool {
    let target = autostart_dir.join(LINUX_AUTOSTART_FILE);
    if !on {
        return match std::fs::remove_file(&target) {
            Ok(()) => true,
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            Err(err) => {
                log::warn!("open-at-login: couldn't remove desktop entry: {err}");
                false
            }
        };
    }
    let Some(contents) = linux_autostart_entry(exe) else {
        log::warn!("open-at-login: refusing invalid executable path for desktop entry");
        return false;
    };
    if let Err(err) = std::fs::create_dir_all(autostart_dir) {
        log::warn!("open-at-login: couldn't create autostart folder: {err}");
        return false;
    }
    let Some((staging, mut file)) = create_temp_autostart_file(autostart_dir) else {
        return false;
    };
    let written = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(err) = written {
        let _ = std::fs::remove_file(&staging);
        log::warn!("open-at-login: couldn't write desktop entry: {err}");
        return false;
    }
    if let Err(err) = std::fs::rename(&staging, &target) {
        let _ = std::fs::remove_file(&staging);
        log::warn!("open-at-login: couldn't install desktop entry: {err}");
        return false;
    }
    true
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};

    use super::{
        LoginItem, is_login_item_isolated, linux_autostart_dir, linux_login_item_in,
        linux_set_open_at_login_in,
    };

    fn autostart_dir() -> Option<PathBuf> {
        let xdg = std::env::var_os("XDG_CONFIG_HOME");
        let home = std::env::var_os("HOME");
        linux_autostart_dir(xdg.as_deref(), home.as_deref())
    }

    pub fn login_item() -> LoginItem {
        if is_login_item_isolated() {
            return LoginItem::NotRegistered;
        }
        let Some(dir) = autostart_dir() else {
            return LoginItem::NotRegistered;
        };
        linux_login_item_in(&dir)
    }

    pub fn set_open_at_login(on: bool) -> bool {
        if is_login_item_isolated() {
            log::info!("open-at-login: refused in a scratch data-dir instance");
            return false;
        }
        let Some(dir) = autostart_dir() else {
            log::warn!("open-at-login: no XDG_CONFIG_HOME or HOME available");
            return false;
        };
        if !on {
            return linux_set_open_at_login_in(&dir, Path::new(""), false);
        }
        let Ok(exe) = std::env::current_exe() else {
            log::warn!("open-at-login: couldn't resolve current executable");
            return false;
        };
        linux_set_open_at_login_in(&dir, &exe, true)
    }
}

#[cfg(target_os = "linux")]
pub use linux::{login_item, set_open_at_login};
