use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginItem {
    Enabled,
    RequiresApproval,
    NotFound,
    NotRegistered,
}

impl LoginItem {
    pub fn from_status(status: isize) -> Self {
        match status {
            1 => LoginItem::Enabled,
            2 => LoginItem::RequiresApproval,
            3 => LoginItem::NotFound,
            _ => LoginItem::NotRegistered,
        }
    }

    pub fn shown_on(self) -> bool {
        matches!(self, LoginItem::Enabled | LoginItem::RequiresApproval)
    }
}

type Waiter = (bool, Box<dyn FnOnce() + Send>);

pub struct ProbeCache<T> {
    known: parking_lot::Mutex<Option<(T, Instant)>>,
    refreshing: AtomicBool,
    generation: AtomicU64,
    waiting: parking_lot::Mutex<Vec<Waiter>>,
    fresh_for: Duration,
}

impl<T: Copy + PartialEq + Send + 'static> ProbeCache<T> {
    pub const fn new(fresh_for: Duration) -> Self {
        Self {
            known: parking_lot::const_mutex(None),
            refreshing: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            waiting: parking_lot::const_mutex(Vec::new()),
            fresh_for,
        }
    }

    pub fn get(&'static self, probe: fn() -> T, on_change: impl FnOnce() + Send + 'static) -> T {
        let known = *self.known.lock();
        match known {
            Some((value, at)) => {
                if at.elapsed() >= self.fresh_for {
                    self.refresh_in_background(probe, on_change, false);
                }
                value
            }
            None => {
                let value = probe();
                self.store(value);
                value
            }
        }
    }

    pub fn peek(
        &'static self,
        probe: fn() -> T,
        on_change: impl FnOnce() + Send + 'static,
    ) -> Option<T> {
        let known = *self.known.lock();
        match known {
            Some((value, at)) => {
                if at.elapsed() >= self.fresh_for {
                    self.refresh_in_background(probe, on_change, false);
                }
                Some(value)
            }
            None => {
                self.refresh_in_background(probe, on_change, true);
                None
            }
        }
    }

    pub fn prewarm(&'static self, probe: fn() -> T) {
        if self.known.lock().is_none() {
            self.refresh_in_background(probe, || {}, false);
        }
    }

    pub fn prewarm_with(
        &'static self,
        probe: fn() -> T,
        on_ready: impl FnOnce(T) + Send + 'static,
    ) {
        if let Some((value, _)) = *self.known.lock() {
            on_ready(value);
            return;
        }
        self.refresh_in_background(
            probe,
            move || {
                if let Some((value, _)) = *self.known.lock() {
                    on_ready(value);
                }
            },
            true,
        );
    }

    pub fn forget(&self) {
        let mut known = self.known.lock();
        self.generation.fetch_add(1, Ordering::AcqRel);
        *known = None;
    }

    pub fn reprobe(&self, probe: fn() -> T) -> T {
        self.forget();
        let value = probe();
        self.store(value);
        value
    }

    fn store(&self, value: T) -> bool {
        let mut known = self.known.lock();
        Self::replace(&mut known, value)
    }

    fn store_if_current(&self, value: T, generation: u64) -> bool {
        let mut known = self.known.lock();
        if self.generation.load(Ordering::Acquire) != generation {
            return false;
        }
        Self::replace(&mut known, value)
    }

    fn replace(known: &mut Option<(T, Instant)>, value: T) -> bool {
        let changed = known.is_none_or(|(old, _)| old != value);
        *known = Some((value, Instant::now()));
        changed
    }

    fn refresh_in_background(
        &'static self,
        probe: fn() -> T,
        on_change: impl FnOnce() + Send + 'static,
        seen_cold: bool,
    ) {
        {
            let cold = seen_cold || self.known.lock().is_none();
            let mut waiting = self.waiting.lock();
            waiting.push((cold, Box::new(on_change)));
            if self.refreshing.swap(true, Ordering::AcqRel) {
                return;
            }
        }
        let generation = self.generation.load(Ordering::Acquire);
        let carried = crate::counted::carried();
        let spawned = std::thread::Builder::new()
            .name("ardia-system-probe".into())
            .spawn(move || {
                let _counting = carried.enter();
                let changed = self.store_if_current(probe(), generation);
                let stale = self.generation.load(Ordering::Acquire) != generation;
                let waiters = {
                    let mut waiting = self.waiting.lock();
                    self.refreshing.store(false, Ordering::Release);
                    std::mem::take(&mut *waiting)
                };
                for (cold, waiter) in waiters {
                    if changed || stale || cold {
                        waiter();
                    }
                }
            });
        if spawned.is_err() {
            let mut waiting = self.waiting.lock();
            self.refreshing.store(false, Ordering::Release);
            waiting.clear();
        }
    }
}

const LOGIN_ITEM_FRESH_FOR: Duration = Duration::from_secs(2);

static LOGIN_ITEM: ProbeCache<LoginItem> = ProbeCache::new(LOGIN_ITEM_FRESH_FOR);
static SCRATCH_INSTANCE: AtomicBool = AtomicBool::new(false);
static LINUX_AUTOSTART_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub const SETTINGS_CAN_CHANGE_SYSTEM: bool = cfg!(target_os = "macos");
pub const LOGIN_ITEM_SUPPORTED: bool = cfg!(any(target_os = "macos", target_os = "linux", windows));
pub const LINUX_AUTOSTART_FILE: &str = "ardia.desktop";
pub const WINDOWS_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const WINDOWS_STARTUP_APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
pub const WINDOWS_RUN_VALUE: &str = "Ardia";

const MAX_DESKTOP_ENTRY_BYTES: u64 = 64 * 1024;
const LINUX_EXEC_RESERVED: &str = " \t\n\"'\\><~|&;$*?#()`=";
const LINUX_EXEC_QUOTED_ESCAPES: &str = "\"`$\\";

pub fn note_instance(scratch: bool) {
    SCRATCH_INSTANCE.store(scratch, Ordering::Relaxed);
}

pub fn login_item_isolated(scratch: bool, data_dir_env: Option<&OsStr>) -> bool {
    scratch || data_dir_env.is_some_and(|dir| !dir.is_empty())
}

fn is_login_item_isolated() -> bool {
    login_item_isolated(
        SCRATCH_INSTANCE.load(Ordering::Relaxed),
        std::env::var_os(ardia_state::persistence::DATA_DIR_ENV).as_deref(),
    )
}

pub fn cached_login_item(on_change: impl FnOnce() + Send + 'static) -> Option<LoginItem> {
    if !LOGIN_ITEM_SUPPORTED {
        return None;
    }
    LOGIN_ITEM.peek(login_item, on_change)
}

pub fn prewarm_login_item() {
    if !LOGIN_ITEM_SUPPORTED {
        return;
    }
    LOGIN_ITEM.prewarm(login_item);
}

pub fn reprobe_login_item() -> LoginItem {
    LOGIN_ITEM.reprobe(login_item)
}

const DEFAULT_BROWSER_FRESH_FOR: Duration = Duration::from_secs(2);

static DEFAULT_BROWSER: ProbeCache<bool> = ProbeCache::new(DEFAULT_BROWSER_FRESH_FOR);

pub fn cached_default_browser(on_change: impl FnOnce() + Send + 'static) -> Option<bool> {
    if !SETTINGS_CAN_CHANGE_SYSTEM {
        return None;
    }
    DEFAULT_BROWSER.peek(is_default_browser, on_change)
}

pub fn prewarm_default_browser_then(on_ready: impl FnOnce(bool) + Send + 'static) {
    DEFAULT_BROWSER.prewarm_with(is_default_browser, on_ready);
}

pub fn reprobe_default_browser() -> bool {
    DEFAULT_BROWSER.reprobe(is_default_browser)
}

pub fn forget_login_item() {
    LOGIN_ITEM.forget();
}

fn is_posix_absolute(path: &OsStr) -> bool {
    path.as_encoded_bytes().starts_with(b"/")
}

pub fn linux_autostart_dir(
    xdg_config_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Option<PathBuf> {
    if let Some(config) = xdg_config_home.filter(|dir| !dir.is_empty() && is_posix_absolute(dir)) {
        return Some(PathBuf::from(config).join("autostart"));
    }
    let home = home.filter(|dir| !dir.is_empty() && is_posix_absolute(dir))?;
    Some(PathBuf::from(home).join(".config").join("autostart"))
}

pub fn linux_escape_exec(path: &str) -> Option<String> {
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

pub fn linux_autostart_entry(exe: &Path) -> Option<String> {
    let raw = exe.to_str()?;
    let exec = linux_escape_exec(raw)?;
    Some(format!(
        "[Desktop Entry]\nType=Application\nName=Ardia\nExec={exec}\nIcon=ardia\nTerminal=false\nStartupNotify=false\nX-GNOME-Autostart-enabled=true\n"
    ))
}

pub fn linux_autostart_enabled(text: &str) -> bool {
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

pub fn linux_login_item_in(autostart_dir: &Path) -> LoginItem {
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

pub fn linux_set_open_at_login_in(autostart_dir: &Path, exe: &Path, on: bool) -> bool {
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

fn is_windows_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
    {
        return true;
    }
    if let Some(rest) = path.strip_prefix(r"\\") {
        let mut parts = rest.split(['\\', '/']);
        let Some(host) = parts.next() else {
            return false;
        };
        if host.is_empty() || host == "." {
            return false;
        }
        return parts.any(|segment| !segment.is_empty());
    }
    false
}

fn strip_windows_verbatim(path: &str) -> &str {
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() > 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\'
        {
            return rest;
        }
    }
    path
}

pub fn windows_run_command(exe: &str) -> Option<String> {
    if exe.is_empty()
        || !is_windows_absolute_path(exe)
        || exe.ends_with('\\')
        || exe.ends_with('/')
        || exe.contains('"')
        || exe.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
    {
        return None;
    }
    Some(format!("\"{exe}\""))
}

pub fn windows_parse_run_executable(stored: &str) -> Option<&str> {
    let trimmed = stored.trim_matches([' ', '\t']);
    if trimmed.is_empty() || trimmed.bytes().any(|byte| byte < 0x20 || byte == 0x7f) {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let (exe, tail) = rest.split_once('"')?;
        if exe.is_empty() || !tail.trim_matches([' ', '\t']).is_empty() {
            return None;
        }
        Some(exe)
    } else if trimmed.contains('"') {
        None
    } else {
        Some(trimmed)
    }
}

pub fn windows_run_value_matches(stored: &str, exe: &str) -> bool {
    if windows_run_command(exe).is_none() {
        return false;
    }
    let Some(parsed) = windows_parse_run_executable(stored) else {
        return false;
    };
    strip_windows_verbatim(parsed).eq_ignore_ascii_case(strip_windows_verbatim(exe))
}

pub fn windows_startup_approved_disabled(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(|first| (first & 1) != 0)
}

#[cfg(target_os = "macos")]
mod mac {
    use super::LoginItem;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{class, msg_send};
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};

    #[link(name = "ServiceManagement", kind = "framework")]
    unsafe extern "C" {}

    fn main_app_service() -> Option<Retained<AnyObject>> {
        let class: &AnyClass = AnyClass::get(c"SMAppService")?;
        unsafe { msg_send![class, mainAppService] }
    }

    fn bundle_url() -> Option<Retained<NSURL>> {
        let bundle: Option<Retained<AnyObject>> =
            unsafe { msg_send![class!(NSBundle), mainBundle] };
        let bundle = bundle?;
        unsafe { msg_send![&*bundle, bundleURL] }
    }

    fn standardized_path(url: &NSURL) -> Option<String> {
        let standard: Option<Retained<NSURL>> = unsafe { msg_send![url, standardizedURL] };
        let path: Option<Retained<NSString>> = unsafe { msg_send![&*standard?, path] };
        path.map(|path| path.to_string())
    }

    pub fn is_default_browser() -> bool {
        let Some(app) = bundle_url() else {
            return false;
        };
        let Some(probe) = NSURL::URLWithString(&NSString::from_str("https://example.com")) else {
            return false;
        };
        let workspace = NSWorkspace::sharedWorkspace();
        let handler: Option<Retained<NSURL>> =
            unsafe { msg_send![&*workspace, URLForApplicationToOpenURL: &*probe] };
        match (handler, standardized_path(&app)) {
            (Some(handler), Some(app)) => standardized_path(&handler).as_deref() == Some(&app),
            _ => false,
        }
    }

    pub fn make_default_browser(done: impl FnOnce() + Send + 'static) {
        let Some(app) = bundle_url() else {
            return done();
        };
        let done = std::sync::Arc::new(parking_lot::Mutex::new(Some(
            Box::new(done) as Box<dyn FnOnce() + Send>
        )));
        let finish = move || {
            if let Some(done) = done.lock().take() {
                done();
            }
        };
        let secure_app = app.clone();
        let carried = crate::counted::carried();
        let then_https: block2::RcBlock<dyn Fn(*mut AnyObject)> = block2::RcBlock::new(
            move |error: *mut AnyObject| {
                let _counting = carried.enter();
                if !error.is_null() {
                    return finish();
                }
                let finish = finish.clone();
                let carried = crate::counted::carried();
                let finished: block2::RcBlock<dyn Fn(*mut AnyObject)> =
                    block2::RcBlock::new(move |_: *mut AnyObject| {
                        let _counting = carried.enter();
                        finish()
                    });
                let workspace = NSWorkspace::sharedWorkspace();
                let scheme = NSString::from_str("https");
                let _: () = unsafe {
                    msg_send![&*workspace, setDefaultApplicationAtURL: &*secure_app, toOpenURLsWithScheme: &*scheme, completionHandler: &*finished]
                };
            },
        );
        let workspace = NSWorkspace::sharedWorkspace();
        let scheme = NSString::from_str("http");
        let _: () = unsafe {
            msg_send![&*workspace, setDefaultApplicationAtURL: &*app, toOpenURLsWithScheme: &*scheme, completionHandler: &*then_https]
        };
    }

    pub fn app_version() -> Option<String> {
        let bundle: Option<Retained<AnyObject>> =
            unsafe { msg_send![class!(NSBundle), mainBundle] };
        let bundle = bundle?;
        let key = NSString::from_str("CFBundleShortVersionString");
        let value: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*bundle, objectForInfoDictionaryKey: &*key] };
        let value = value?;
        let is_string: bool = unsafe { msg_send![&*value, isKindOfClass: class!(NSString)] };
        if !is_string {
            return None;
        }
        let text: Retained<NSString> = unsafe { Retained::cast_unchecked(value) };
        Some(text.to_string()).filter(|text| !text.is_empty())
    }

    pub fn login_item() -> LoginItem {
        if super::is_login_item_isolated() {
            return LoginItem::NotRegistered;
        }
        let Some(service) = main_app_service() else {
            return LoginItem::NotRegistered;
        };
        let status: isize = unsafe { msg_send![&*service, status] };
        LoginItem::from_status(status)
    }

    pub fn set_open_at_login(on: bool) -> bool {
        if super::is_login_item_isolated() {
            log::info!("open-at-login: refused in a scratch data-dir instance");
            return false;
        }
        let Some(service) = main_app_service() else {
            return false;
        };
        let mut error: *mut AnyObject = std::ptr::null_mut();
        let done: bool = if on {
            unsafe { msg_send![&*service, registerAndReturnError: &mut error] }
        } else {
            unsafe { msg_send![&*service, unregisterAndReturnError: &mut error] }
        };
        done
    }
}

#[cfg(target_os = "macos")]
pub use mac::{
    app_version, is_default_browser, login_item, make_default_browser, set_open_at_login,
};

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

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY,
        REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW,
        RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };

    use super::{
        LoginItem, WINDOWS_RUN_KEY, WINDOWS_RUN_VALUE, WINDOWS_STARTUP_APPROVED_KEY,
        is_login_item_isolated, windows_run_command, windows_run_value_matches,
        windows_startup_approved_disabled,
    };

    const MAX_RUN_VALUE_BYTES: u32 = 64 * 1024;

    struct RegKey(HKEY);

    impl Drop for RegKey {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_key(subkey: &str, access: u32) -> Result<RegKey, u32> {
        let subkey = wide(subkey);
        let mut handle: HKEY = std::ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, access, &mut handle) };
        if status == ERROR_SUCCESS {
            Ok(RegKey(handle))
        } else {
            Err(status)
        }
    }

    fn create_key(subkey: &str, access: u32) -> Result<RegKey, u32> {
        let subkey = wide(subkey);
        let mut handle: HKEY = std::ptr::null_mut();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                access,
                std::ptr::null(),
                &mut handle,
                std::ptr::null_mut(),
            )
        };
        if status == ERROR_SUCCESS {
            Ok(RegKey(handle))
        } else {
            Err(status)
        }
    }

    fn query_run_value() -> Option<String> {
        let key = open_key(WINDOWS_RUN_KEY, KEY_QUERY_VALUE).ok()?;
        let name = wide(WINDOWS_RUN_VALUE);
        let mut kind: REG_VALUE_TYPE = 0;
        let mut byte_len: u32 = 0;
        let probe = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                std::ptr::null_mut(),
                &mut byte_len,
            )
        };
        if probe != ERROR_SUCCESS
            || kind != REG_SZ
            || byte_len == 0
            || byte_len > MAX_RUN_VALUE_BYTES
        {
            return None;
        }
        let mut units = vec![0u16; (byte_len as usize).div_ceil(2)];
        let mut bytes = u32::try_from(units.len().saturating_mul(2)).ok()?;
        let read = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                units.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if read != ERROR_SUCCESS || kind != REG_SZ {
            return None;
        }
        let count = (bytes as usize / 2).min(units.len());
        let slice = &units[..count];
        let end = slice
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(slice.len());
        String::from_utf16(&slice[..end]).ok()
    }

    fn startup_disabled_by_user() -> bool {
        let Ok(key) = open_key(WINDOWS_STARTUP_APPROVED_KEY, KEY_QUERY_VALUE) else {
            return false;
        };
        let name = wide(WINDOWS_RUN_VALUE);
        let mut kind: REG_VALUE_TYPE = 0;
        let mut data = [0u8; 32];
        let mut bytes = data.len() as u32;
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut bytes,
            )
        };
        if status != ERROR_SUCCESS || kind != REG_BINARY {
            return false;
        }
        windows_startup_approved_disabled(&data[..(bytes as usize).min(data.len())])
    }

    fn current_exe_string() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        exe.to_str().map(str::to_owned)
    }

    pub fn login_item() -> LoginItem {
        if is_login_item_isolated() {
            return LoginItem::NotRegistered;
        }
        let Some(exe) = current_exe_string() else {
            return LoginItem::NotFound;
        };
        if windows_run_command(&exe).is_none() {
            return LoginItem::NotFound;
        }
        let Some(stored) = query_run_value() else {
            return LoginItem::NotRegistered;
        };
        if !windows_run_value_matches(&stored, &exe) {
            return LoginItem::NotRegistered;
        }
        if startup_disabled_by_user() {
            LoginItem::RequiresApproval
        } else {
            LoginItem::Enabled
        }
    }

    pub fn set_open_at_login(on: bool) -> bool {
        if is_login_item_isolated() {
            log::info!("open-at-login: refused in a scratch data-dir instance");
            return false;
        }
        let name = wide(WINDOWS_RUN_VALUE);
        if !on {
            let key = match open_key(WINDOWS_RUN_KEY, KEY_SET_VALUE) {
                Ok(key) => key,
                Err(ERROR_FILE_NOT_FOUND) => return true,
                Err(status) => {
                    log::warn!("open-at-login: couldn't open Run key ({status})");
                    return false;
                }
            };
            let status = unsafe { RegDeleteValueW(key.0, name.as_ptr()) };
            if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
                return true;
            }
            log::warn!("open-at-login: couldn't remove Run value ({status})");
            return false;
        }
        let Some(exe) = current_exe_string() else {
            log::warn!("open-at-login: couldn't resolve current executable");
            return false;
        };
        let Some(command) = windows_run_command(&exe) else {
            log::warn!("open-at-login: refusing invalid executable path for Run key");
            return false;
        };
        let key = match create_key(WINDOWS_RUN_KEY, KEY_SET_VALUE) {
            Ok(key) => key,
            Err(status) => {
                log::warn!("open-at-login: couldn't open or create Run key ({status})");
                return false;
            }
        };
        let encoded = wide(&command);
        let Ok(bytes) = u32::try_from(encoded.len().saturating_mul(2)) else {
            return false;
        };
        let status = unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_SZ,
                encoded.as_ptr().cast(),
                bytes,
            )
        };
        if status != ERROR_SUCCESS {
            log::warn!("open-at-login: couldn't write Run value ({status})");
            return false;
        }
        true
    }
}

#[cfg(windows)]
pub use win::{login_item, set_open_at_login};

#[cfg(not(target_os = "macos"))]
pub fn app_version() -> Option<String> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn is_default_browser() -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn make_default_browser(done: impl FnOnce() + Send + 'static) {
    done();
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn login_item() -> LoginItem {
    LoginItem::NotRegistered
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub fn set_open_at_login(_on: bool) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn settings_is_offered_login_item_on_linux_and_windows_but_not_default_browser() {
        DEFAULT_BROWSER.reprobe(is_default_browser);
        let probed = reprobe_login_item();
        assert!(DEFAULT_BROWSER.known.lock().is_some());
        assert!(LOGIN_ITEM.known.lock().is_some());
        assert_eq!(cached_default_browser(|| {}), None);
        if LOGIN_ITEM_SUPPORTED {
            assert_eq!(cached_login_item(|| {}), Some(probed));
        } else {
            assert_eq!(cached_login_item(|| {}), None);
        }
    }

    #[test]
    fn login_item_is_isolated_for_scratch_and_custom_data_dir_instances() {
        assert!(!login_item_isolated(false, None));
        assert!(!login_item_isolated(false, Some(OsStr::new(""))));
        assert!(login_item_isolated(true, None));
        assert!(login_item_isolated(
            false,
            Some(OsStr::new("/tmp/ardia-scratch"))
        ));
        assert!(login_item_isolated(
            true,
            Some(OsStr::new("/tmp/ardia-scratch"))
        ));
    }

    #[test]
    fn linux_autostart_dir_prefers_absolute_xdg_config_home_then_home() {
        assert_eq!(
            linux_autostart_dir(
                Some(OsStr::new("/custom/config")),
                Some(OsStr::new("/home/alice")),
            ),
            Some(PathBuf::from("/custom/config").join("autostart"))
        );
        assert_eq!(
            linux_autostart_dir(
                Some(OsStr::new("relative/config")),
                Some(OsStr::new("/home/alice")),
            ),
            Some(
                PathBuf::from("/home/alice")
                    .join(".config")
                    .join("autostart")
            )
        );
        assert_eq!(
            linux_autostart_dir(Some(OsStr::new("")), Some(OsStr::new("/home/alice"))),
            Some(
                PathBuf::from("/home/alice")
                    .join(".config")
                    .join("autostart")
            )
        );
        assert_eq!(
            linux_autostart_dir(None, Some(OsStr::new("relative-home"))),
            None
        );
        assert_eq!(linux_autostart_dir(None, None), None);
    }

    #[test]
    fn linux_escape_exec_quotes_special_chars_and_rejects_control_or_relative_paths() {
        assert_eq!(
            linux_escape_exec("/usr/bin/ardia").as_deref(),
            Some("/usr/bin/ardia")
        );
        assert_eq!(
            linux_escape_exec("/opt/My Ardia/ardia").as_deref(),
            Some("\"/opt/My Ardia/ardia\"")
        );
        assert_eq!(
            linux_escape_exec("/opt/100%/ardia").as_deref(),
            Some("/opt/100%%/ardia")
        );
        assert_eq!(
            linux_escape_exec(r#"/opt/a"b$c`d\e/ardia"#).as_deref(),
            Some(r#""/opt/a\\"b\\$c\\`d\\\\e/ardia""#)
        );
        for invalid in [
            "",
            "relative/ardia",
            "/usr/bin/ardia\nHidden=false",
            "/usr/bin/ardia\rExec=evil",
            "/usr/bin/ardia\0bad",
            "/usr/bin/ardia\tbad",
            "/usr/bin/ardia\x7fbad",
        ] {
            assert_eq!(linux_escape_exec(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn linux_autostart_round_trips_atomically_and_honors_hidden_and_disable() {
        let root = tempfile::tempdir().expect("tempdir");
        let autostart = root.path().join("autostart");
        let exe = Path::new("/opt/Ardia Browser/ardia");

        assert_eq!(linux_login_item_in(&autostart), LoginItem::NotRegistered);
        assert!(linux_set_open_at_login_in(&autostart, exe, false));

        assert!(linux_set_open_at_login_in(&autostart, exe, true));
        assert_eq!(linux_login_item_in(&autostart), LoginItem::Enabled);
        assert!(linux_set_open_at_login_in(&autostart, exe, true));
        assert_eq!(linux_login_item_in(&autostart), LoginItem::Enabled);

        let entry_path = autostart.join(LINUX_AUTOSTART_FILE);
        let text = std::fs::read_to_string(&entry_path).expect("desktop entry");
        assert!(text.contains("[Desktop Entry]\n"));
        assert!(text.contains("Type=Application\n"));
        assert!(text.contains("Name=Ardia\n"));
        assert!(text.contains("Exec=\"/opt/Ardia Browser/ardia\"\n"));
        assert!(text.contains("StartupNotify=false\n"));
        assert!(text.contains("X-GNOME-Autostart-enabled=true\n"));

        let entries: Vec<_> = std::fs::read_dir(&autostart)
            .expect("read_dir")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(entries, vec![OsStr::new(LINUX_AUTOSTART_FILE)]);

        std::fs::write(&entry_path, format!("{text}Hidden=true\n")).expect("write hidden");
        assert_eq!(linux_login_item_in(&autostart), LoginItem::NotRegistered);

        std::fs::write(
            &entry_path,
            text.replace(
                "X-GNOME-Autostart-enabled=true",
                "X-GNOME-Autostart-enabled=false",
            ),
        )
        .expect("write gnome disabled");
        assert_eq!(linux_login_item_in(&autostart), LoginItem::NotRegistered);

        std::fs::write(&entry_path, format!("{text}\n[Other Group]\nHidden=true\n"))
            .expect("write other group");
        assert_eq!(linux_login_item_in(&autostart), LoginItem::Enabled);

        assert!(!linux_set_open_at_login_in(
            &autostart,
            Path::new("/bad\npath/ardia"),
            true,
        ));
        assert_eq!(linux_login_item_in(&autostart), LoginItem::Enabled);

        assert!(linux_set_open_at_login_in(&autostart, exe, false));
        assert!(!entry_path.exists());
        assert_eq!(linux_login_item_in(&autostart), LoginItem::NotRegistered);
        assert!(linux_set_open_at_login_in(&autostart, exe, false));

        #[cfg(unix)]
        {
            let target = root.path().join("outside-target");
            std::fs::write(&target, "untouched").expect("write target");
            std::os::unix::fs::symlink(&target, &entry_path).expect("symlink");
            assert!(linux_set_open_at_login_in(&autostart, exe, true));
            assert_eq!(
                std::fs::read_to_string(&target).expect("read target"),
                "untouched"
            );
            assert!(
                !std::fs::symlink_metadata(&entry_path)
                    .expect("metadata")
                    .file_type()
                    .is_symlink()
            );
            assert_eq!(linux_login_item_in(&autostart), LoginItem::Enabled);
        }
    }

    #[test]
    fn windows_run_command_quotes_valid_paths_and_rejects_unsafe_paths() {
        assert_eq!(
            windows_run_command(r"C:\Program Files\Ardia\ardia.exe").as_deref(),
            Some(r#""C:\Program Files\Ardia\ardia.exe""#)
        );
        assert_eq!(
            windows_run_command(r"\\server\share\Ardia\ardia.exe").as_deref(),
            Some(r#""\\server\share\Ardia\ardia.exe""#)
        );
        assert_eq!(
            windows_run_command(r"\\?\C:\Program Files\Ardia\ardia.exe").as_deref(),
            Some(r#""\\?\C:\Program Files\Ardia\ardia.exe""#)
        );
        for invalid in [
            "",
            "ardia.exe",
            r"relative\ardia.exe",
            "C:ardia.exe",
            r"C:\Ardia\",
            r#"C:\Ardia"evil\ardia.exe"#,
            "C:\\Ardia\\ardia.exe\0",
            "C:\\Ardia\n\\ardia.exe",
            "C:\\Ardia\r\\ardia.exe",
            "C:\\Ardia\t\\ardia.exe",
            "C:\\Ardia\x7f\\ardia.exe",
            r"\\",
            r"\\server",
            r"\\server\",
        ] {
            assert_eq!(windows_run_command(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn windows_run_value_matching_handles_quoting_case_and_rejects_mismatches() {
        let exe = r"C:\Users\Alice\AppData\Local\Programs\Ardia\Ardia.exe";
        assert!(windows_run_value_matches(
            r#""C:\Users\Alice\AppData\Local\Programs\Ardia\Ardia.exe""#,
            exe,
        ));
        assert!(windows_run_value_matches(
            r#"  "c:\users\alice\appdata\local\programs\ardia\ardia.exe"  "#,
            exe,
        ));
        assert!(windows_run_value_matches(exe, exe));
        assert!(windows_run_value_matches(
            r#""\\?\C:\Users\Alice\AppData\Local\Programs\Ardia\Ardia.exe""#,
            exe,
        ));
        assert!(!windows_run_value_matches(
            r#""C:\Users\Alice\AppData\Local\Programs\Ardia\Ardia.exe" --other"#,
            exe,
        ));
        assert!(!windows_run_value_matches(
            r#""C:\Users\Alice\AppData\Local\Programs\Ardia\Ardia.exe"#,
            exe,
        ));
        assert!(!windows_run_value_matches(r#""C:\Other\Ardia.exe""#, exe,));
        assert!(!windows_run_value_matches(
            "\"C:\\Users\\Alice\\AppData\\Local\\Programs\\Ardia\\Ardia.exe\"\n",
            exe,
        ));
        assert!(!windows_run_value_matches(
            r#""relative\ardia.exe""#,
            r"relative\ardia.exe"
        ));
        assert!(!windows_startup_approved_disabled(&[]));
        assert!(!windows_startup_approved_disabled(&[0x02, 0, 0, 0]));
        assert!(windows_startup_approved_disabled(&[0x03, 0, 0, 0]));
    }

    #[test]
    fn login_status_maps_like_the_old_module() {
        assert_eq!(LoginItem::from_status(1), LoginItem::Enabled);
        assert_eq!(LoginItem::from_status(2), LoginItem::RequiresApproval);
        assert_eq!(LoginItem::from_status(3), LoginItem::NotFound);
        assert_eq!(LoginItem::from_status(0), LoginItem::NotRegistered);
        assert!(LoginItem::RequiresApproval.shown_on());
        assert!(!LoginItem::NotFound.shown_on());
    }

    fn wait_until(done: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        done()
    }

    static FIRST_PROBES: AtomicUsize = AtomicUsize::new(0);
    static FIRST_CACHE: ProbeCache<u8> = ProbeCache::new(Duration::from_secs(60));

    fn first_probe() -> u8 {
        FIRST_PROBES.fetch_add(1, Ordering::SeqCst);
        7
    }

    #[test]
    fn a_fresh_value_is_served_without_probing_again() {
        assert_eq!(FIRST_CACHE.get(first_probe, || {}), 7);
        assert_eq!(FIRST_CACHE.get(first_probe, || {}), 7);
        assert_eq!(FIRST_CACHE.get(first_probe, || {}), 7);
        assert_eq!(FIRST_PROBES.load(Ordering::SeqCst), 1);
    }

    static STALE_VALUE: AtomicUsize = AtomicUsize::new(1);
    static STALE_CACHE: ProbeCache<usize> = ProbeCache::new(Duration::ZERO);

    fn stale_probe() -> usize {
        STALE_VALUE.load(Ordering::SeqCst)
    }

    #[test]
    fn a_stale_value_answers_at_once_and_refreshes_off_the_caller() {
        assert_eq!(STALE_CACHE.get(stale_probe, || {}), 1);
        STALE_VALUE.store(2, Ordering::SeqCst);
        let changed = std::sync::Arc::new(AtomicBool::new(false));
        let noted = std::sync::Arc::clone(&changed);
        assert_eq!(
            STALE_CACHE.get(stale_probe, move || noted.store(true, Ordering::SeqCst)),
            1
        );
        assert!(wait_until(|| changed.load(Ordering::SeqCst)));
        assert!(wait_until(|| !STALE_CACHE
            .refreshing
            .load(Ordering::SeqCst)));
        STALE_VALUE.store(2, Ordering::SeqCst);
        assert_eq!(STALE_CACHE.get(stale_probe, || {}), 2);
    }

    static WARM_PROBES: AtomicUsize = AtomicUsize::new(0);
    static WARM_CACHE: ProbeCache<u8> = ProbeCache::new(Duration::from_secs(60));

    fn warm_probe() -> u8 {
        WARM_PROBES.fetch_add(1, Ordering::SeqCst);
        3
    }

    static RACE_VALUE: AtomicUsize = AtomicUsize::new(1);
    static RACE_GATE: parking_lot::Mutex<()> = parking_lot::const_mutex(());
    static RACE_CACHE: ProbeCache<usize> = ProbeCache::new(Duration::ZERO);

    static RACE_PROBING: AtomicBool = AtomicBool::new(false);

    fn slow_probe() -> usize {
        let seen = RACE_VALUE.load(Ordering::SeqCst);
        RACE_PROBING.store(true, Ordering::SeqCst);
        drop(RACE_GATE.lock());
        seen
    }

    #[test]
    fn a_refresh_that_started_before_forget_never_overwrites_the_newer_value() {
        assert_eq!(RACE_CACHE.get(slow_probe, || {}), 1);
        RACE_PROBING.store(false, Ordering::SeqCst);
        let gate = RACE_GATE.lock();
        assert_eq!(RACE_CACHE.get(slow_probe, || {}), 1);
        assert!(wait_until(|| RACE_PROBING.load(Ordering::SeqCst)));
        RACE_CACHE.forget();
        RACE_VALUE.store(2, Ordering::SeqCst);
        RACE_CACHE.store(2);
        drop(gate);
        assert!(wait_until(|| !RACE_CACHE.refreshing.load(Ordering::SeqCst)));
        assert_eq!(RACE_CACHE.known.lock().map(|(value, _)| value), Some(2));
    }

    static COLD_PROBES: AtomicUsize = AtomicUsize::new(0);
    static COLD_CACHE: ProbeCache<u8> = ProbeCache::new(Duration::from_secs(60));

    fn cold_probe() -> u8 {
        COLD_PROBES.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(50));
        5
    }

    #[test]
    fn a_cold_peek_answers_pending_and_signals_when_the_probe_lands() {
        let landed = std::sync::Arc::new(AtomicBool::new(false));
        let noted = std::sync::Arc::clone(&landed);
        assert_eq!(
            COLD_CACHE.peek(cold_probe, move || noted.store(true, Ordering::SeqCst)),
            None
        );
        assert!(wait_until(|| landed.load(Ordering::SeqCst)));
        assert_eq!(COLD_CACHE.peek(cold_probe, || {}), Some(5));
        assert_eq!(COLD_PROBES.load(Ordering::SeqCst), 1);
    }

    static PREWARM_GATE: parking_lot::Mutex<()> = parking_lot::const_mutex(());
    static PREWARM_PROBING: AtomicBool = AtomicBool::new(false);
    static PREWARM_CACHE: ProbeCache<u8> = ProbeCache::new(Duration::from_secs(60));

    fn gated_probe() -> u8 {
        PREWARM_PROBING.store(true, Ordering::SeqCst);
        drop(PREWARM_GATE.lock());
        9
    }

    #[test]
    fn a_cold_peek_during_the_prewarm_still_hears_when_the_probe_lands() {
        let gate = PREWARM_GATE.lock();
        PREWARM_CACHE.prewarm(gated_probe);
        assert!(wait_until(|| PREWARM_PROBING.load(Ordering::SeqCst)));
        let landed = std::sync::Arc::new(AtomicBool::new(false));
        let noted = std::sync::Arc::clone(&landed);
        assert_eq!(
            PREWARM_CACHE.peek(gated_probe, move || noted.store(true, Ordering::SeqCst)),
            None
        );
        drop(gate);
        assert!(wait_until(|| landed.load(Ordering::SeqCst)));
        assert_eq!(PREWARM_CACHE.peek(gated_probe, || {}), Some(9));
    }

    static LANDED_CACHE: ProbeCache<u8> = ProbeCache::new(Duration::from_secs(60));

    fn landed_probe() -> u8 {
        4
    }

    #[test]
    fn a_cold_peek_whose_prewarm_lands_before_it_registers_still_hears() {
        LANDED_CACHE.store(landed_probe());
        let landed = std::sync::Arc::new(AtomicBool::new(false));
        let noted = std::sync::Arc::clone(&landed);
        LANDED_CACHE.refresh_in_background(
            landed_probe,
            move || noted.store(true, Ordering::SeqCst),
            true,
        );
        assert!(
            wait_until(|| landed.load(Ordering::SeqCst)),
            "the peek that answered pending is told the value is there"
        );
    }

    static REPROBE_VALUE: AtomicUsize = AtomicUsize::new(1);
    static REPROBE_CACHE: ProbeCache<usize> = ProbeCache::new(Duration::from_secs(60));

    fn reprobe_probe() -> usize {
        REPROBE_VALUE.load(Ordering::SeqCst)
    }

    #[test]
    fn a_reprobe_after_a_change_replaces_a_fresh_answer_at_once() {
        assert_eq!(REPROBE_CACHE.get(reprobe_probe, || {}), 1);
        REPROBE_VALUE.store(2, Ordering::SeqCst);
        assert_eq!(REPROBE_CACHE.get(reprobe_probe, || {}), 1);
        assert_eq!(REPROBE_CACHE.reprobe(reprobe_probe), 2);
        assert_eq!(REPROBE_CACHE.get(reprobe_probe, || {}), 2);
    }

    #[test]
    fn a_prewarmed_value_needs_no_probe_on_first_use_and_forget_probes_again() {
        WARM_CACHE.prewarm(warm_probe);
        assert!(wait_until(|| WARM_CACHE.known.lock().is_some()));
        assert_eq!(WARM_CACHE.get(warm_probe, || {}), 3);
        assert_eq!(WARM_PROBES.load(Ordering::SeqCst), 1);
        WARM_CACHE.forget();
        assert_eq!(WARM_CACHE.get(warm_probe, || {}), 3);
        assert_eq!(WARM_PROBES.load(Ordering::SeqCst), 2);
    }
}
