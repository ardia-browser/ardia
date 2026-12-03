use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ardia_engine::{BrowserEngine, Services};
use ardia_state::BrowserState;
use parking_lot::{Condvar, Mutex};
use serde_json::{Map, Value, json};

use crate::coordinator::AppCoordinator;
use crate::folder_watch::FolderWatcher;

pub const SCRIPTS_DIR: &str = "Scripts";
const EXTENSION_DIR: &str = "extension";
const GENERATION_FILE: &str = "generation";
const STATUS_FILE: &str = "status.json";
const LOCK_FILE: &str = ".lock";
const MANIFEST_FILE: &str = "manifest.json";
const STATUS_VERSION: i64 = 1;
const MANIFEST_LIMIT: u64 = 1 << 20;
const GENERATION_LIMIT: u64 = 64;
const STATUS_LIMIT: u64 = 1 << 20;
const LOCK_ATTEMPTS: usize = 200;
const LOCK_RETRY: Duration = Duration::from_millis(50);
const DEFAULT_POLL: Duration = Duration::from_secs(2);
const BUSY_FIRST_RETRY: Duration = Duration::from_millis(150);
const BUSY_MAX_RETRY: Duration = Duration::from_secs(2);
const BLOCKED_MESSAGE: &str =
    "Ardia Scripts can only hold content scripts, and the engine blocked this copy.";

const TOP_KEYS: &[&str] = &[
    "manifest_version",
    "name",
    "version",
    "description",
    "content_scripts",
];
const ENTRY_KEYS: &[&str] = &[
    "matches",
    "exclude_matches",
    "include_globs",
    "exclude_globs",
    "js",
    "css",
    "run_at",
    "all_frames",
    "world",
    "match_about_blank",
    "match_origin_as_fallback",
];
const STRING_LIST_KEYS: &[&str] = &[
    "matches",
    "exclude_matches",
    "include_globs",
    "exclude_globs",
    "js",
    "css",
];
const FLAG_KEYS: &[&str] = &[
    "all_frames",
    "match_about_blank",
    "match_origin_as_fallback",
];
const RUN_ATS: &[&str] = &["document_start", "document_end", "document_idle"];
const WORLDS: &[&str] = &["ISOLATED", "MAIN"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderState {
    Empty,
    Busy,
    Pending {
        generation: Option<i64>,
    },
    Absent {
        generation: i64,
        path: String,
    },
    Invalid {
        generation: i64,
        path: String,
        error: String,
    },
    Ready {
        generation: i64,
        path: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserScriptsFolder {
    pub state: FolderState,
    pub token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptsOutcome {
    Ok,
    Disabled,
    Removed,
    Error(String),
}

impl ScriptsOutcome {
    fn to_json(&self) -> Value {
        match self {
            Self::Ok => json!({ "ok": true }),
            Self::Disabled => json!({ "disabled": true }),
            Self::Removed => json!({ "removed": true }),
            Self::Error(error) => json!({ "error": error }),
        }
    }

    fn from_json(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        if obj.get("ok") == Some(&Value::Bool(true)) {
            return Some(Self::Ok);
        }
        if obj.get("disabled") == Some(&Value::Bool(true)) {
            return Some(Self::Disabled);
        }
        if obj.get("removed") == Some(&Value::Bool(true)) {
            return Some(Self::Removed);
        }
        obj.get("error")
            .and_then(Value::as_str)
            .map(|error| Self::Error(error.to_owned()))
    }

    fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    fn wanted(&self) -> Wanted {
        match self {
            Self::Removed => Wanted::Absent,
            Self::Ok | Self::Disabled | Self::Error(_) => Wanted::Present,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wanted {
    Present,
    Absent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Applied {
    generation: i64,
    wanted: Wanted,
    token: Option<String>,
    outcome: ScriptsOutcome,
}

pub fn scripts_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(SCRIPTS_DIR)
}

fn extension_path_string(data_dir: &Path) -> String {
    let base = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    base.join(SCRIPTS_DIR)
        .join(EXTENSION_DIR)
        .to_string_lossy()
        .into_owned()
}

pub fn parse_generation(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<i64>().ok()
}

fn read_regular_text(path: &Path, limit: u64) -> Result<Option<String>, io::Error> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK);
    }
    let file = match opts.open(path) {
        Ok(file) => file,
        Err(problem) if problem.kind() == io::ErrorKind::NotFound => return Ok(None),
        #[cfg(unix)]
        Err(problem) if problem.raw_os_error() == Some(libc::ELOOP) => return Ok(None),
        Err(problem) => return Err(problem),
    };
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Ok(None);
    }
    if meta.len() > limit {
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, "too large"));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, "too large"));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid utf8"))
}

fn read_generation_file(path: &Path) -> Option<i64> {
    read_regular_text(path, GENERATION_LIMIT)
        .ok()
        .flatten()
        .and_then(|text| parse_generation(&text))
}

fn generation_mark(path: &Path) -> String {
    match read_regular_text(path, GENERATION_LIMIT).ok().flatten() {
        Some(text) => text.trim().to_owned(),
        None => "-".to_owned(),
    }
}

fn is_plain_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir())
}

fn check_file(ext: &Path, relative: &str, at: &str) -> Result<(), String> {
    let quoted = format!("{at}: \"{relative}\"");
    let parts: Vec<&str> = relative.split('/').collect();
    let malformed = relative.is_empty()
        || relative.contains('\0')
        || relative.contains('\\')
        || parts
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..");
    if malformed {
        return Err(format!(
            "{quoted} must be a plain relative path inside the extension"
        ));
    }
    let mut current = ext.to_path_buf();
    for (index, part) in parts.iter().enumerate() {
        current.push(part);
        let Ok(meta) = std::fs::symlink_metadata(&current) else {
            return Err(format!("{quoted} is missing"));
        };
        let last = index == parts.len() - 1;
        let ok = if last {
            meta.file_type().is_file()
        } else {
            meta.file_type().is_dir()
        };
        if !ok {
            return Err(format!("{quoted} must be a plain file, not a link"));
        }
    }
    Ok(())
}

pub fn validate_extension(ext: &Path) -> Result<(), String> {
    let manifest_path = ext.join(MANIFEST_FILE);
    let text = match read_regular_text(&manifest_path, MANIFEST_LIMIT) {
        Ok(Some(text)) => text,
        Ok(None) => return Err("manifest.json is missing or isn't a plain file".into()),
        Err(problem) if problem.kind() == io::ErrorKind::FileTooLarge => {
            return Err("manifest.json is too large".into());
        }
        Err(_) => return Err("manifest.json is missing or isn't a plain file".into()),
    };
    let Value::Object(manifest) = serde_json::from_str::<Value>(&text)
        .map_err(|_| "manifest.json isn't a JSON object".to_owned())?
    else {
        return Err("manifest.json isn't a JSON object".into());
    };
    let mut extras: Vec<&str> = manifest
        .keys()
        .map(String::as_str)
        .filter(|key| !TOP_KEYS.contains(key))
        .collect();
    extras.sort_unstable();
    if let Some(extra) = extras.first() {
        return Err(format!("manifest.json may not contain \"{extra}\""));
    }
    let version_ok = manifest
        .get("manifest_version")
        .and_then(Value::as_f64)
        .is_some_and(|version| version == 3.0);
    if !version_ok {
        return Err("manifest_version must be 3".into());
    }
    if !manifest.get("name").is_some_and(Value::is_string) {
        return Err("name must be a string".into());
    }
    if !manifest.get("version").is_some_and(Value::is_string) {
        return Err("version must be a string".into());
    }
    if let Some(description) = manifest.get("description")
        && !description.is_string()
    {
        return Err("description must be a string".into());
    }
    let Some(entries) = manifest.get("content_scripts").and_then(Value::as_array) else {
        return Err("content_scripts must be a list".into());
    };
    for (index, item) in entries.iter().enumerate() {
        let at = format!("content_scripts[{index}]");
        let Some(entry) = item.as_object() else {
            return Err(format!("{at} must be an object"));
        };
        let mut entry_extras: Vec<&str> = entry
            .keys()
            .map(String::as_str)
            .filter(|key| !ENTRY_KEYS.contains(key))
            .collect();
        entry_extras.sort_unstable();
        if let Some(extra) = entry_extras.first() {
            return Err(format!("{at} may not contain \"{extra}\""));
        }
        for key in STRING_LIST_KEYS {
            if let Some(value) = entry.get(*key) {
                let ok = value
                    .as_array()
                    .is_some_and(|list| list.iter().all(Value::is_string));
                if !ok {
                    return Err(format!("{at}.{key} must be a list of strings"));
                }
            }
        }
        for key in FLAG_KEYS {
            if let Some(value) = entry.get(*key)
                && !value.is_boolean()
            {
                return Err(format!("{at}.{key} must be true or false"));
            }
        }
        if let Some(run_at) = entry.get("run_at") {
            let ok = run_at
                .as_str()
                .is_some_and(|value| RUN_ATS.contains(&value));
            if !ok {
                return Err(format!(
                    "{at}.run_at must be document_start, document_end or document_idle"
                ));
            }
        }
        if let Some(world) = entry.get("world") {
            let ok = world.as_str().is_some_and(|value| WORLDS.contains(&value));
            if !ok {
                return Err(format!("{at}.world must be ISOLATED or MAIN"));
            }
        }
        for key in ["js", "css"] {
            if let Some(files) = entry.get(key).and_then(Value::as_array) {
                for file in files.iter().filter_map(Value::as_str) {
                    check_file(ext, file, &format!("{at}.{key}"))?;
                }
            }
        }
    }
    Ok(())
}

fn node_stamp(path: &Path) -> String {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return "-".to_owned();
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        format!("{}:{}", meta.ino(), meta.mode())
    }
    #[cfg(not(unix))]
    {
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{mtime}:{}", meta.len())
    }
}

pub fn signature(data_dir: &Path) -> String {
    let dir = scripts_dir(data_dir);
    let ext = dir.join(EXTENSION_DIR);
    format!(
        "{}|{}|{}",
        generation_mark(&dir.join(GENERATION_FILE)),
        generation_mark(&ext.join(GENERATION_FILE)),
        node_stamp(&ext)
    )
}

pub fn token(data_dir: &Path) -> String {
    let dir = scripts_dir(data_dir);
    let ext = dir.join(EXTENSION_DIR);
    let folder = match std::fs::symlink_metadata(&dir) {
        Ok(meta) => {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| format!("{}.{}", d.as_secs(), d.subsec_nanos()))
                .unwrap_or_else(|| "0.0".to_owned());
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                format!("{mtime}:{}", meta.ino())
            }
            #[cfg(not(unix))]
            {
                mtime
            }
        }
        Err(_) => "-".to_owned(),
    };
    format!(
        "{folder}|{}|{}|{}",
        generation_mark(&dir.join(GENERATION_FILE)),
        generation_mark(&ext.join(GENERATION_FILE)),
        node_stamp(&ext)
    )
}

#[cfg(unix)]
struct SharedLock(File);

#[cfg(unix)]
impl SharedLock {
    fn acquire(dir: &Path, attempts: usize, retry: Duration) -> Option<Self> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o644)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(dir.join(LOCK_FILE))
            .ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        for attempt in 0..attempts {
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0 {
                return Some(Self(file));
            }
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EWOULDBLOCK) || attempt + 1 == attempts {
                return None;
            }
            std::thread::sleep(retry);
        }
        None
    }
}

#[cfg(unix)]
impl Drop for SharedLock {
    fn drop(&mut self) {
        use std::os::fd::AsRawFd;
        unsafe {
            libc::flock(self.0.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

fn snapshot(data_dir: &Path, dir: &Path) -> FolderState {
    let path = extension_path_string(data_dir);
    let written = read_generation_file(&dir.join(GENERATION_FILE));
    if !is_plain_dir(dir) {
        return FolderState::Invalid {
            generation: written.unwrap_or(0),
            path,
            error: "Scripts isn't a plain folder".into(),
        };
    }
    let ext = dir.join(EXTENSION_DIR);
    let Ok(meta) = std::fs::symlink_metadata(&ext) else {
        return match written {
            Some(generation) => FolderState::Absent { generation, path },
            None => FolderState::Empty,
        };
    };
    if !meta.file_type().is_dir() {
        return FolderState::Invalid {
            generation: written.unwrap_or(0),
            path,
            error: "Scripts/extension isn't a plain folder".into(),
        };
    }
    let Some(inner) = read_generation_file(&ext.join(GENERATION_FILE)) else {
        return FolderState::Pending {
            generation: written,
        };
    };
    if let Some(written) = written
        && inner < written
    {
        return FolderState::Pending {
            generation: Some(written),
        };
    }
    if let Err(error) = validate_extension(&ext) {
        return FolderState::Invalid {
            generation: inner,
            path,
            error,
        };
    }
    FolderState::Ready {
        generation: inner,
        path,
    }
}

pub fn read_folder_with_retries(
    data_dir: &Path,
    lock_attempts: usize,
    lock_retry: Duration,
) -> UserScriptsFolder {
    let dir = scripts_dir(data_dir);
    if std::fs::symlink_metadata(&dir).is_err()
        && let Err(problem) = std::fs::create_dir_all(&dir)
    {
        return UserScriptsFolder {
            state: FolderState::Invalid {
                generation: 0,
                path: extension_path_string(data_dir),
                error: format!("Couldn't create Scripts: {problem}"),
            },
            token: String::new(),
        };
    }
    if !is_plain_dir(&dir) {
        return UserScriptsFolder {
            state: FolderState::Invalid {
                generation: 0,
                path: extension_path_string(data_dir),
                error: "Scripts isn't a plain folder".into(),
            },
            token: token(data_dir),
        };
    }
    #[cfg(unix)]
    let _held = match SharedLock::acquire(&dir, lock_attempts, lock_retry) {
        Some(held) => held,
        None => {
            return UserScriptsFolder {
                state: FolderState::Busy,
                token: String::new(),
            };
        }
    };
    #[cfg(not(unix))]
    let _ = (lock_attempts, lock_retry);
    let state = snapshot(data_dir, &dir);
    let tok = token(data_dir);
    UserScriptsFolder { state, token: tok }
}

pub fn read_folder(data_dir: &Path) -> UserScriptsFolder {
    read_folder_with_retries(data_dir, LOCK_ATTEMPTS, LOCK_RETRY)
}

pub fn read_status(data_dir: &Path) -> Option<String> {
    read_regular_text(&scripts_dir(data_dir).join(STATUS_FILE), STATUS_LIMIT)
        .ok()
        .flatten()
}

pub fn write_status(data_dir: &Path, json: &str) -> io::Result<()> {
    if json.len() as u64 > STATUS_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "status.json is too large",
        ));
    }
    let dir = scripts_dir(data_dir);
    if std::fs::symlink_metadata(&dir).is_err() {
        std::fs::create_dir_all(&dir)?;
    }
    if !is_plain_dir(&dir) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Scripts isn't a plain folder",
        ));
    }
    let temp = dir.join(format!(
        ".status.json.{}.{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o644)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = opts.open(&temp)?;
    let wrote = file
        .write_all(json.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(problem) = wrote {
        let _ = std::fs::remove_file(&temp);
        return Err(problem);
    }
    if let Err(problem) = std::fs::rename(&temp, dir.join(STATUS_FILE)) {
        let _ = std::fs::remove_file(&temp);
        return Err(problem);
    }
    Ok(())
}

fn without_private(path: &str) -> &str {
    path.strip_prefix("/private")
        .filter(|rest| {
            rest.starts_with("/tmp/") || rest.starts_with("/var/") || rest.starts_with("/etc/")
        })
        .unwrap_or(path)
}

fn loaded_from(ext: &Value, path: &str) -> bool {
    ext.get("path")
        .and_then(Value::as_str)
        .is_some_and(|loaded| {
            !loaded.is_empty() && without_private(loaded) == without_private(path)
        })
}

fn scripts_targets(
    coordinator: &AppCoordinator,
    state: &BrowserState,
) -> BTreeMap<String, Vec<String>> {
    let mut targets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut taken: HashMap<String, usize> = HashMap::new();
    for id in state.profile_order.iter() {
        let Some(profile) = state.profiles.get(id) else {
            continue;
        };
        if id.is_incognito() {
            continue;
        }
        let base = if profile.name.trim().is_empty() {
            id.as_str().to_owned()
        } else {
            profile.name.trim().to_owned()
        };
        let seen = taken.entry(base.clone()).or_insert(0);
        *seen += 1;
        let name = if *seen == 1 {
            base
        } else {
            format!("{base} ({seen})")
        };
        if coordinator.engine_profile(id).is_none() {
            continue;
        }
        let folder = crate::reconcile::canonical_profile_folder(state, id);
        targets.entry(folder).or_default().push(name);
    }
    targets
}

async fn list_extensions(
    engine: &Arc<dyn BrowserEngine>,
    profile: &str,
) -> Result<Vec<Value>, String> {
    let reply = Services::new(engine.as_ref(), profile)
        .extensions()
        .list()
        .await
        .map_err(|e| e.to_string())?;
    Ok(reply
        .get("extensions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

async fn load_in_profile(
    engine: &Arc<dyn BrowserEngine>,
    profile: &str,
    path: &str,
) -> ScriptsOutcome {
    let list = match list_extensions(engine, profile).await {
        Ok(list) => list,
        Err(error) => return ScriptsOutcome::Error(error),
    };
    if let Some(existing) = list.iter().find(|ext| loaded_from(ext, path)) {
        let enabled = existing.get("enabled") == Some(&Value::Bool(true));
        let blocked = existing.get("blockedByPolicy") == Some(&Value::Bool(true));
        if !enabled && !blocked {
            if let Some(id) = existing.get("id").and_then(Value::as_str) {
                return match Services::new(engine.as_ref(), profile)
                    .extensions()
                    .reload(id)
                    .await
                {
                    Ok(_) => ScriptsOutcome::Disabled,
                    Err(error) => ScriptsOutcome::Error(error.to_string()),
                };
            }
        }
    }
    let installed = match Services::new(engine.as_ref(), profile)
        .extensions()
        .install(path)
        .await
    {
        Ok(reply) => reply,
        Err(error) => return ScriptsOutcome::Error(error.to_string()),
    };
    let Some(id) = installed.get("id").and_then(Value::as_str) else {
        return ScriptsOutcome::Error("The extension didn't load.".into());
    };
    let after = match list_extensions(engine, profile).await {
        Ok(list) => list,
        Err(error) => return ScriptsOutcome::Error(error),
    };
    let Some(loaded) = after
        .iter()
        .find(|ext| ext.get("id").and_then(Value::as_str) == Some(id))
    else {
        return ScriptsOutcome::Error("The extension didn't load.".into());
    };
    if loaded.get("enabled") == Some(&Value::Bool(true)) {
        return ScriptsOutcome::Ok;
    }
    if loaded.get("blockedByPolicy") == Some(&Value::Bool(true)) {
        let message = loaded
            .get("errors")
            .and_then(Value::as_array)
            .and_then(|errors| errors.first())
            .and_then(Value::as_str)
            .unwrap_or(BLOCKED_MESSAGE);
        return ScriptsOutcome::Error(message.to_owned());
    }
    let state = loaded
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("UNKNOWN");
    if state == "DISABLED" {
        ScriptsOutcome::Disabled
    } else {
        ScriptsOutcome::Error(format!("The extension is {}.", state.to_lowercase()))
    }
}

async fn unload_in_profile(
    engine: &Arc<dyn BrowserEngine>,
    profile: &str,
    path: &str,
) -> ScriptsOutcome {
    let list = match list_extensions(engine, profile).await {
        Ok(list) => list,
        Err(error) => return ScriptsOutcome::Error(error),
    };
    for ext in list.iter().filter(|ext| loaded_from(ext, path)) {
        if let Some(id) = ext.get("id").and_then(Value::as_str)
            && let Err(error) = Services::new(engine.as_ref(), profile)
                .extensions()
                .uninstall(id)
                .await
        {
            return ScriptsOutcome::Error(error.to_string());
        }
    }
    ScriptsOutcome::Removed
}

fn with_unload_error(unloaded: ScriptsOutcome, refused: &str) -> ScriptsOutcome {
    match unloaded {
        ScriptsOutcome::Error(error) => ScriptsOutcome::Error(format!(
            "{refused} (and the loaded copy couldn't be removed: {error})"
        )),
        _ => ScriptsOutcome::Error(refused.to_owned()),
    }
}

fn format_status(generation: i64, profiles: &BTreeMap<String, ScriptsOutcome>) -> String {
    let mut map = Map::new();
    for (name, outcome) in profiles {
        map.insert(name.clone(), outcome.to_json());
    }
    serde_json::to_string_pretty(&json!({
        "version": STATUS_VERSION,
        "generation": generation,
        "profiles": map,
    }))
    .unwrap_or_default()
}

struct Inner {
    watching: bool,
    stopped: bool,
    running: bool,
    again: bool,
    seeded: bool,
    last_status: Option<String>,
    last_signature: Option<String>,
    last_targets: BTreeMap<String, Vec<String>>,
    applied: HashMap<String, Applied>,
    retry_at: Option<Instant>,
    retry_wait: Duration,
    rearms: u64,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            watching: false,
            stopped: false,
            running: false,
            again: false,
            seeded: false,
            last_status: None,
            last_signature: None,
            last_targets: BTreeMap::new(),
            applied: HashMap::new(),
            retry_at: None,
            retry_wait: BUSY_FIRST_RETRY,
            rearms: 0,
        }
    }
}

pub struct UserScripts {
    data_dir: PathBuf,
    coordinator: Weak<AppCoordinator>,
    watcher: FolderWatcher,
    poll_interval: Duration,
    lock_attempts: usize,
    lock_retry: Duration,
    inner: Mutex<Inner>,
    wakeup: Condvar,
}

impl UserScripts {
    pub fn start(coordinator: &Arc<AppCoordinator>, data_dir: PathBuf) -> Arc<Self> {
        Self::start_with_options(
            coordinator,
            data_dir,
            DEFAULT_POLL,
            LOCK_ATTEMPTS,
            LOCK_RETRY,
        )
    }

    pub fn start_with_options(
        coordinator: &Arc<AppCoordinator>,
        data_dir: PathBuf,
        poll_interval: Duration,
        lock_attempts: usize,
        lock_retry: Duration,
    ) -> Arc<Self> {
        let controller = Arc::new_cyclic(|me: &Weak<Self>| {
            let watch_me = me.clone();
            let watcher = FolderWatcher::new(Box::new(move |_| {
                if let Some(controller) = watch_me.upgrade() {
                    controller.on_folder_event();
                }
            }));
            Self {
                data_dir,
                coordinator: Arc::downgrade(coordinator),
                watcher,
                poll_interval,
                lock_attempts,
                lock_retry,
                inner: Mutex::new(Inner::default()),
                wakeup: Condvar::new(),
            }
        });
        let worker_me = Arc::downgrade(&controller);
        let _ = crate::counted::thread_under(
            "ardia-user-scripts",
            crate::counted::token(),
            move || Self::heartbeat_loop(worker_me),
        );
        controller.sync();
        controller
    }

    pub fn stop(&self) {
        {
            let mut inner = self.inner.lock();
            inner.stopped = true;
            inner.watching = false;
            inner.retry_at = None;
        }
        self.wakeup.notify_all();
        self.watcher.stop();
    }

    pub fn sync(self: &Arc<Self>) {
        let Some(coordinator) = self.coordinator.upgrade() else {
            return;
        };
        let on = coordinator.program_control_on();
        let targets = if on {
            scripts_targets(&coordinator, &coordinator.store().snapshot())
        } else {
            BTreeMap::new()
        };
        let (changed, start_watch, stop_watch) = {
            let mut inner = self.inner.lock();
            if inner.stopped {
                return;
            }
            let was = inner.watching;
            let same_targets = inner.last_targets == targets;
            if on == was && same_targets {
                return;
            }
            inner.watching = on;
            inner.last_targets = targets;
            if on && !was {
                inner.last_signature = Some(signature(&self.data_dir));
            }
            if !on {
                inner.retry_at = None;
            }
            (on, on && !was, !on && was)
        };
        if start_watch {
            let dir = scripts_dir(&self.data_dir);
            let _ = std::fs::create_dir_all(&dir);
            self.watcher.watch(vec![dir.to_string_lossy().into_owned()]);
            self.wakeup.notify_all();
        } else if stop_watch {
            self.watcher.stop();
            self.wakeup.notify_all();
        }
        if changed {
            self.schedule();
        }
    }

    fn rearm_watcher(&self) {
        let dir = scripts_dir(&self.data_dir);
        let _ = std::fs::create_dir_all(&dir);
        if self.watcher.watching() {
            self.watcher.rearm();
        } else {
            self.watcher.watch(vec![dir.to_string_lossy().into_owned()]);
        }
    }

    pub fn wake(self: &Arc<Self>) {
        let watching = {
            let mut inner = self.inner.lock();
            if inner.stopped || !inner.watching {
                return;
            }
            inner.rearms += 1;
            inner.last_signature = None;
            true
        };
        if watching {
            self.rearm_watcher();
            self.wakeup.notify_all();
            self.schedule();
        }
    }

    pub fn poll_now(self: &Arc<Self>) {
        self.check_signature_drift();
    }

    fn on_folder_event(self: &Arc<Self>) {
        let now_sig = signature(&self.data_dir);
        let should_run = {
            let mut inner = self.inner.lock();
            if inner.stopped || !inner.watching {
                return;
            }
            let changed = inner.last_signature.as_deref() != Some(now_sig.as_str());
            if changed {
                inner.last_signature = Some(now_sig);
            }
            changed || inner.retry_at.is_some()
        };
        if should_run {
            self.schedule();
        }
    }

    fn check_signature_drift(self: &Arc<Self>) {
        let (watching, due_retry) = {
            let mut inner = self.inner.lock();
            if inner.stopped || !inner.watching {
                return;
            }
            let due = inner.retry_at.is_some_and(|at| Instant::now() >= at);
            if due {
                inner.retry_at = None;
            }
            (true, due)
        };
        if !watching {
            return;
        }
        let now_sig = signature(&self.data_dir);
        let drifted = {
            let mut inner = self.inner.lock();
            if inner.stopped || !inner.watching {
                return;
            }
            let drifted = inner.last_signature.as_deref() != Some(now_sig.as_str());
            if drifted {
                inner.last_signature = Some(now_sig);
                inner.rearms += 1;
            }
            drifted
        };
        if drifted {
            self.rearm_watcher();
            self.schedule();
        } else if due_retry {
            self.schedule();
        }
    }

    fn heartbeat_loop(me: Weak<Self>) {
        loop {
            let Some(controller) = me.upgrade() else {
                return;
            };
            let wait = {
                let mut inner = controller.inner.lock();
                while !inner.stopped && !inner.watching {
                    controller.wakeup.wait(&mut inner);
                }
                if inner.stopped {
                    return;
                }
                let until_retry = inner
                    .retry_at
                    .map(|at| at.saturating_duration_since(Instant::now()));
                let delay = until_retry.map_or(controller.poll_interval, |r| {
                    r.min(controller.poll_interval)
                });
                let _ = controller.wakeup.wait_for(&mut inner, delay);
                !inner.stopped && inner.watching
            };
            if wait {
                controller.check_signature_drift();
            }
        }
    }

    pub fn schedule(self: &Arc<Self>) {
        let start = {
            let mut inner = self.inner.lock();
            if inner.stopped || !inner.watching {
                return;
            }
            if inner.running {
                inner.again = true;
                return;
            }
            inner.running = true;
            inner.again = false;
            true
        };
        if !start {
            return;
        }
        let Some(coordinator) = self.coordinator.upgrade() else {
            self.inner.lock().running = false;
            return;
        };
        let me = Arc::clone(self);
        coordinator.post(move |coordinator| {
            let weak_coord = coordinator.weak();
            coordinator.spawn(async move {
                me.run_flight(weak_coord).await;
            });
        });
    }

    fn seed_if_needed(&self, coordinator: &AppCoordinator) {
        let should_seed = {
            let mut inner = self.inner.lock();
            if inner.seeded {
                false
            } else {
                inner.seeded = true;
                true
            }
        };
        if !should_seed {
            return;
        }
        let raw = read_status(&self.data_dir);
        let parsed = raw
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        let mut inner = self.inner.lock();
        inner.last_status = raw;
        let Some(doc) = parsed.as_ref().and_then(Value::as_object) else {
            return;
        };
        if doc.get("version").and_then(Value::as_i64) != Some(STATUS_VERSION) {
            return;
        }
        let Some(generation) = doc.get("generation").and_then(Value::as_i64) else {
            return;
        };
        let Some(profiles) = doc.get("profiles").and_then(Value::as_object) else {
            return;
        };
        let state = coordinator.store().snapshot();
        for (folder, names) in scripts_targets(coordinator, &state) {
            let parsed_outcomes: Vec<Option<ScriptsOutcome>> = names
                .iter()
                .map(|name| profiles.get(name).and_then(ScriptsOutcome::from_json))
                .collect();
            let Some(first) = parsed_outcomes.first().and_then(Option::as_ref) else {
                continue;
            };
            if first.is_error()
                || parsed_outcomes
                    .iter()
                    .any(|item| item.as_ref() != Some(first))
            {
                continue;
            }
            inner.applied.insert(
                folder,
                Applied {
                    generation,
                    wanted: first.wanted(),
                    token: None,
                    outcome: first.clone(),
                },
            );
        }
    }

    fn arm_retry(&self) {
        {
            let mut inner = self.inner.lock();
            if inner.stopped || !inner.watching {
                return;
            }
            let wait = inner.retry_wait;
            inner.retry_at = Some(Instant::now() + wait);
            inner.retry_wait = (wait.saturating_mul(2)).min(BUSY_MAX_RETRY);
        }
        self.wakeup.notify_all();
    }

    fn clear_retry(&self) {
        let mut inner = self.inner.lock();
        inner.retry_at = None;
        inner.retry_wait = BUSY_FIRST_RETRY;
    }

    async fn run_flight(self: Arc<Self>, coordinator: Weak<AppCoordinator>) {
        loop {
            self.reconcile_once(&coordinator).await;
            let repeat = {
                let mut inner = self.inner.lock();
                if inner.again && !inner.stopped && inner.watching {
                    inner.again = false;
                    true
                } else {
                    inner.running = false;
                    false
                }
            };
            if !repeat {
                break;
            }
        }
    }

    async fn reconcile_once(&self, coordinator_weak: &Weak<AppCoordinator>) {
        let Some(coordinator) = coordinator_weak.upgrade() else {
            return;
        };
        if !coordinator.program_control_on() {
            return;
        }
        let Some(engine) = coordinator.engine() else {
            return;
        };
        self.seed_if_needed(&coordinator);
        let folder = read_folder_with_retries(&self.data_dir, self.lock_attempts, self.lock_retry);
        if !coordinator.program_control_on() || self.inner.lock().again {
            return;
        }
        let (generation, refused, load_path, unload_path) = match &folder.state {
            FolderState::Empty => {
                self.clear_retry();
                return;
            }
            FolderState::Busy | FolderState::Pending { .. } => {
                self.arm_retry();
                return;
            }
            FolderState::Absent { generation, path } => {
                self.clear_retry();
                (*generation, None, None, Some(path.as_str()))
            }
            FolderState::Invalid {
                generation,
                path,
                error,
            } => {
                self.clear_retry();
                (*generation, Some(error.as_str()), None, Some(path.as_str()))
            }
            FolderState::Ready { generation, path } => {
                self.clear_retry();
                (*generation, None, Some(path.as_str()), None)
            }
        };
        let wanted = if load_path.is_some() {
            Wanted::Present
        } else {
            Wanted::Absent
        };
        let targets = scripts_targets(&coordinator, &coordinator.store().snapshot());
        let mut outcomes: HashMap<String, ScriptsOutcome> = HashMap::new();
        for profile in targets.keys() {
            let cached = if refused.is_none() {
                self.inner.lock().applied.get(profile).and_then(|done| {
                    let same_token = done
                        .token
                        .as_deref()
                        .is_none_or(|tok| tok == folder.token.as_str());
                    (done.generation == generation && done.wanted == wanted && same_token)
                        .then(|| done.outcome.clone())
                })
            } else {
                None
            };
            let outcome = match cached.clone() {
                Some(outcome) => outcome,
                None => {
                    if let Some(refused) = refused {
                        match unload_path {
                            Some(path) => with_unload_error(
                                unload_in_profile(&engine, profile, path).await,
                                refused,
                            ),
                            None => ScriptsOutcome::Error(refused.to_owned()),
                        }
                    } else if let Some(path) = load_path {
                        load_in_profile(&engine, profile, path).await
                    } else if let Some(path) = unload_path {
                        unload_in_profile(&engine, profile, path).await
                    } else {
                        ScriptsOutcome::Removed
                    }
                }
            };
            if cached.is_none() && token(&self.data_dir) != folder.token {
                let mut inner = self.inner.lock();
                inner.applied.remove(profile);
                inner.again = true;
                return;
            }
            if !outcome.is_error() {
                self.inner.lock().applied.insert(
                    profile.clone(),
                    Applied {
                        generation,
                        wanted,
                        token: Some(folder.token.clone()),
                        outcome: outcome.clone(),
                    },
                );
            }
            outcomes.insert(profile.clone(), outcome);
            if !coordinator.program_control_on() {
                return;
            }
        }
        if self.inner.lock().again || !coordinator.program_control_on() {
            return;
        }
        let mut profile_status: BTreeMap<String, ScriptsOutcome> = BTreeMap::new();
        for (folder_key, names) in &targets {
            if let Some(outcome) = outcomes.get(folder_key) {
                for name in names {
                    profile_status.insert(name.clone(), outcome.clone());
                }
            }
        }
        let encoded = format_status(generation, &profile_status);
        let status_missing = !scripts_dir(&self.data_dir).join(STATUS_FILE).exists();
        let same_status = self.inner.lock().last_status.as_deref() == Some(encoded.as_str());
        if same_status && !status_missing {
            return;
        }
        if let Err(problem) = write_status(&self.data_dir, &encoded) {
            log::warn!("[scripts] couldn't write status.json: {problem}");
            return;
        }
        let mut inner = self.inner.lock();
        inner.last_status = Some(encoded);
        inner.last_signature = Some(signature(&self.data_dir));
    }

    #[cfg(test)]
    pub fn rearms(&self) -> u64 {
        self.inner.lock().rearms
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_engine::{BrowserEngine, EngineProfileId, MockBrowserEngine};
    use ardia_state::BrowserState;
    use ardia_state::persistence::session::{LoadOptions, SessionData};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn write_generation(data_dir: &Path, generation: i64, script_body: &str) {
        let dir = scripts_dir(data_dir);
        let ext = dir.join(EXTENSION_DIR);
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("script.js"), script_body).unwrap();
        let manifest = json!({
            "manifest_version": 3,
            "name": "Ardia Scripts",
            "version": format!("0.0.{generation}"),
            "content_scripts": [
                {
                    "matches": ["https://example.com/*"],
                    "js": ["script.js"],
                    "run_at": "document_idle",
                    "world": "ISOLATED"
                }
            ]
        });
        std::fs::write(ext.join(MANIFEST_FILE), manifest.to_string()).unwrap();
        std::fs::write(ext.join(GENERATION_FILE), format!("{generation}\n")).unwrap();
        std::fs::write(dir.join(GENERATION_FILE), format!("{generation}\n")).unwrap();
    }

    fn setup_coordinator(
        data_dir: &Path,
        installs: Arc<AtomicUsize>,
        uninstalls: Arc<AtomicUsize>,
    ) -> (Arc<AppCoordinator>, Arc<MockBrowserEngine>) {
        let mut session = SessionData::fresh(LoadOptions::default());
        session.settings.cli_control = true;
        let store = Arc::new(ardia_state::BrowserStore::in_memory(
            BrowserState::from_session(session, 1_795_000_000_000),
            ardia_state::ids::IdGen::with_launch("user-scripts-test"),
        ));
        let engine = Arc::new(MockBrowserEngine::started());
        let loaded_path: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        {
            let loaded = Arc::clone(&loaded_path);
            engine.set_service_handler("ac_extensions_list", move |_, _| {
                let current = loaded.lock().clone();
                let list = match current {
                    Some(path) => json!([{
                        "id": "scripts-ext-id",
                        "name": "Ardia Scripts",
                        "path": path,
                        "enabled": true,
                        "state": "ENABLED",
                        "blockedByPolicy": false,
                        "errors": []
                    }]),
                    None => json!([]),
                };
                Ok(json!({ "extensions": list }))
            });
        }
        {
            let loaded = Arc::clone(&loaded_path);
            let installs = Arc::clone(&installs);
            engine.set_service_handler("ac_extensions_install", move |_, args| {
                let path = args["path"].as_str().unwrap_or_default().to_owned();
                *loaded.lock() = Some(path);
                installs.fetch_add(1, Ordering::SeqCst);
                Ok(json!({ "id": "scripts-ext-id" }))
            });
        }
        {
            let loaded = Arc::clone(&loaded_path);
            let uninstalls = Arc::clone(&uninstalls);
            engine.set_service_handler("ac_extensions_uninstall", move |_, _| {
                *loaded.lock() = None;
                uninstalls.fetch_add(1, Ordering::SeqCst);
                Ok(json!({ "ok": true }))
            });
        }
        let shared_engine: Arc<dyn BrowserEngine> = engine.clone();
        let app = AppCoordinator::new(
            store.clone(),
            shared_engine,
            crate::CoordinatorConfig {
                data_dir: Some(data_dir.to_path_buf()),
                ..crate::CoordinatorConfig::default()
            },
        );
        let default_profile = store.snapshot().profile_order[0].clone();
        app.bridge
            .lock()
            .profiles
            .insert(default_profile, EngineProfileId::from_raw(1).unwrap());
        (app, engine)
    }

    fn pump_until(app: &Arc<AppCoordinator>, condition: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            app.pump();
            if condition() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("timed out waiting for user scripts condition");
    }

    #[test]
    fn manifest_validation_rejects_extra_keys_and_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        write_generation(dir.path(), 1, "console.log(1);");
        let folder = read_folder(dir.path());
        assert!(matches!(
            folder.state,
            FolderState::Ready { generation: 1, .. }
        ));

        let ext = scripts_dir(dir.path()).join(EXTENSION_DIR);
        let bad = json!({
            "manifest_version": 3,
            "name": "Ardia Scripts",
            "version": "1",
            "permissions": ["tabs"],
            "content_scripts": []
        });
        std::fs::write(ext.join(MANIFEST_FILE), bad.to_string()).unwrap();
        let invalid = read_folder(dir.path());
        assert!(matches!(
            invalid.state,
            FolderState::Invalid { ref error, .. } if error.contains("permissions")
        ));

        #[cfg(unix)]
        {
            write_generation(dir.path(), 2, "console.log(2);");
            let secret = dir.path().join("outside.js");
            std::fs::write(&secret, "secret").unwrap();
            std::fs::remove_file(ext.join("script.js")).unwrap();
            std::os::unix::fs::symlink(&secret, ext.join("script.js")).unwrap();
            let linked = read_folder(dir.path());
            assert!(matches!(
                linked.state,
                FolderState::Invalid { ref error, .. } if error.contains("plain file, not a link")
            ));
        }
    }

    #[test]
    fn generation_updates_recover_after_busy_lock_and_missed_watcher_events() {
        let dir = tempfile::tempdir().unwrap();
        let installs = Arc::new(AtomicUsize::new(0));
        let uninstalls = Arc::new(AtomicUsize::new(0));
        let (app, _engine) =
            setup_coordinator(dir.path(), Arc::clone(&installs), Arc::clone(&uninstalls));
        let scripts = UserScripts::start_with_options(
            &app,
            dir.path().to_path_buf(),
            Duration::from_millis(100),
            2,
            Duration::from_millis(10),
        );

        write_generation(dir.path(), 1, "console.log('gen1');");
        scripts.poll_now();
        pump_until(&app, || {
            read_status(dir.path())
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .and_then(|v| v["generation"].as_i64())
                == Some(1)
        });
        assert_eq!(installs.load(Ordering::SeqCst), 1);

        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let lock_file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(scripts_dir(dir.path()).join(LOCK_FILE))
                .unwrap();
            assert_eq!(
                unsafe { libc::flock(lock_file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
                0
            );
            write_generation(dir.path(), 2, "console.log('gen2');");
            scripts.poll_now();
            app.pump();
            assert_eq!(installs.load(Ordering::SeqCst), 1);
            unsafe {
                libc::flock(lock_file.as_raw_fd(), libc::LOCK_UN);
            }
            drop(lock_file);
        }
        #[cfg(not(unix))]
        {
            write_generation(dir.path(), 2, "console.log('gen2');");
        }

        pump_until(&app, || {
            read_status(dir.path())
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .and_then(|v| v["generation"].as_i64())
                == Some(2)
        });
        assert_eq!(installs.load(Ordering::SeqCst), 2);

        scripts.watcher.stop();
        let rearms_before = scripts.rearms();
        write_generation(dir.path(), 3, "console.log('gen3');");
        pump_until(&app, || {
            read_status(dir.path())
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .and_then(|v| v["generation"].as_i64())
                == Some(3)
        });
        assert_eq!(installs.load(Ordering::SeqCst), 3);
        assert!(scripts.rearms() > rearms_before);

        std::fs::remove_dir_all(scripts_dir(dir.path()).join(EXTENSION_DIR)).unwrap();
        std::fs::write(scripts_dir(dir.path()).join(GENERATION_FILE), "4\n").unwrap();
        pump_until(&app, || {
            read_status(dir.path())
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .and_then(|v| v["generation"].as_i64())
                == Some(4)
        });
        assert_eq!(uninstalls.load(Ordering::SeqCst), 1);
        let profile_name = {
            let state = app.store().snapshot();
            let id = &state.profile_order[0];
            state.profiles[id].name.clone()
        };
        let status: Value = serde_json::from_str(&read_status(dir.path()).unwrap()).unwrap();
        assert_eq!(status["profiles"][&profile_name]["removed"], json!(true));

        scripts.stop();
    }
}
