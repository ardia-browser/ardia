use std::path::{Path, PathBuf};

pub const ENV_HUB_PATH: &str = "ARDIA_LADYBIRD_HUB";
pub const ENV_APP_PATH: &str = "ARDIA_LADYBIRD_APP";

pub fn hub_path() -> Option<PathBuf> {
    if let Ok(path) = std::env::var(ENV_HUB_PATH)
        && !path.is_empty()
    {
        let candidate = PathBuf::from(path);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    if let Ok(app) = std::env::var(ENV_APP_PATH)
        && !app.is_empty()
    {
        let candidate = PathBuf::from(app).join("Contents/MacOS/ladybird-hub");
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    default_hub_candidates()
        .into_iter()
        .find(|candidate| is_executable(candidate))
}

pub fn available() -> bool {
    crate::coordinator::AppCoordinator::SUPPORTS_LADYBIRD && hub_path().is_some()
}

pub fn unavailable_reason() -> &'static str {
    if crate::coordinator::AppCoordinator::SUPPORTS_LADYBIRD {
        "Ladybird.app was not found in /Applications (or set ARDIA_LADYBIRD_APP / ARDIA_LADYBIRD_HUB)."
    } else {
        "Experimental Ladybird embedding is currently supported on macOS only."
    }
}

fn default_hub_candidates() -> Vec<PathBuf> {
    let mut candidates = vec![PathBuf::from(
        "/Applications/Ladybird.app/Contents/MacOS/ladybird-hub",
    )];
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        candidates.push(
            PathBuf::from(home).join("Applications/Ladybird.app/Contents/MacOS/ladybird-hub"),
        );
    }
    candidates
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
