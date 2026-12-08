use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ardia_state::ids::TabId;

use crate::control_scope::PerScope;
use crate::coordinator::AppCoordinator;

pub const SHIMS_SUBPATH: &str = "Applications/Chromium Apps.localized";

pub struct InstalledApp {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone)]
pub(crate) struct ShimsFolder {
    pub dir: PathBuf,
    pub data_dir: PathBuf,
}

#[derive(Clone, Default)]
struct ShimsCache {
    scanned_at: Option<SystemTime>,
    apps: Vec<ShimApp>,
}

#[derive(Clone)]
struct ShimApp {
    name: String,
    path: PathBuf,
    start_url: String,
}

static CACHE: PerScope<ShimsCache> = PerScope::new();

impl AppCoordinator {
    pub fn installed_app_for(&self, tab: &TabId) -> Option<InstalledApp> {
        let url = self
            .store
            .snapshot()
            .tab(tab.as_str())
            .filter(|page| !page.profile_id.is_incognito())
            .map(|page| page.url.clone())?;
        if !cfg!(target_os = "macos") || self.runs_in_webkit(tab) {
            return None;
        }
        let data_dir = self.config.data_dir.clone()?;
        let home = std::env::var_os("HOME")?;
        let folder = ShimsFolder {
            dir: PathBuf::from(home).join(SHIMS_SUBPATH),
            data_dir,
        };
        installed_app_matching(&folder, &url)
    }

    pub(crate) fn open_installed_app(&self, app: &InstalledApp) -> bool {
        let path = app.path.to_string_lossy().to_string();
        self.open_file_path(&path)
    }
}

pub(crate) fn installed_app_matching(folder: &ShimsFolder, url: &str) -> Option<InstalledApp> {
    let origin = origin_of(url)?;
    apps_in(folder)
        .iter()
        .find(|app| origin_of(&app.start_url).as_deref() == Some(origin.as_str()))
        .map(|app| InstalledApp {
            name: app.name.clone(),
            path: app.path.clone(),
        })
}

fn apps_in(folder: &ShimsFolder) -> Vec<ShimApp> {
    let changed = std::fs::metadata(&folder.dir)
        .and_then(|meta| meta.modified())
        .ok();
    CACHE.with(|cache| {
        if let Some(changed) = changed
            && cache.scanned_at == Some(changed)
        {
            return cache.apps.clone();
        }
        let apps = scan(folder);
        cache.scanned_at = changed;
        cache.apps = apps.clone();
        apps
    })
}

fn scan(folder: &ShimsFolder) -> Vec<ShimApp> {
    let Ok(entries) = std::fs::read_dir(&folder.dir) else {
        return Vec::new();
    };
    let chromium_prefix = folder.data_dir.join("Chromium");
    let mut apps = Vec::new();
    for entry in entries.flatten() {
        let app_dir = entry.path();
        if !app_dir.extension().is_some_and(|ext| ext == "app") {
            continue;
        }
        let Some((name, user_data_dir, start_url)) =
            read_shim_plist(&app_dir.join("Contents/Info.plist"))
        else {
            continue;
        };
        if !Path::new(&user_data_dir).starts_with(&chromium_prefix) {
            continue;
        }
        apps.push(ShimApp {
            name,
            path: app_dir,
            start_url,
        });
    }
    apps.sort_by(|a, b| a.name.cmp(&b.name));
    apps
}

fn read_shim_plist(path: &Path) -> Option<(String, String, String)> {
    let plist = std::fs::read_to_string(path).ok()?;
    let name = plist_string(&plist, "CrAppModeShortcutName")?;
    let start_url = plist_string(&plist, "CrAppModeShortcutURL")?;
    let user_data_dir = plist_string(&plist, "CrAppModeUserDataDir")?;
    Some((name, user_data_dir, start_url))
}

fn plist_string(plist: &str, key: &str) -> Option<String> {
    let key_open = format!("<key>{key}</key>");
    let key_at = plist.find(&key_open)?;
    let rest = &plist[key_at + key_open.len()..];
    let value_start = rest.find("<string>")? + "<string>".len();
    let value_end = value_start + rest[value_start..].find("</string>")?;
    Some(unescape(&rest[value_start..value_end]))
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

pub(crate) fn origin_of(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    match parsed.port() {
        Some(port) => Some(format!("{}://{host}:{port}", parsed.scheme())),
        None => Some(format!("{}://{host}", parsed.scheme())),
    }
}

#[cfg(test)]
pub(crate) fn clear_injected_shims() {
    CACHE.with(|cache| *cache = ShimsCache::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_shim(dir: &Path, name: &str, start_url: &str, data_dir: &Path) {
        let app = dir.join(format!("{name}.app/Contents"));
        std::fs::create_dir_all(&app).unwrap();
        let plist = format!(
            "<plist><dict>\
             <key>CrAppModeShortcutName</key><string>{name}</string>\
             <key>CrAppModeShortcutURL</key><string>{start_url}</string>\
             <key>CrAppModeUserDataDir</key><string>{}</string>\
             </dict></plist>",
            data_dir.to_string_lossy()
        );
        std::fs::write(app.join("Info.plist"), plist).unwrap();
    }

    fn folder(dir: &Path) -> ShimsFolder {
        ShimsFolder {
            dir: dir.to_path_buf(),
            data_dir: PathBuf::from("/Users/me").join("Ardia"),
        }
    }

    #[test]
    fn plist_values_are_read_and_unescaped() {
        let scratch = tempfile::tempdir().unwrap();
        write_shim(
            scratch.path(),
            "Notes",
            "https://notes.example/?a=1&b=2",
            &Path::new("/Users/me/Ardia/Chromium")
                .join("-")
                .join("Web Applications")
                .join("_crx_1"),
        );
        let app = scratch.path().join("Notes.app");
        let (name, data_dir, url) = read_shim_plist(&app.join("Contents/Info.plist")).unwrap();
        assert_eq!(name, "Notes");
        assert_eq!(url, "https://notes.example/?a=1&b=2");
        assert_eq!(
            data_dir,
            Path::new("/Users/me/Ardia/Chromium")
                .join("-")
                .join("Web Applications")
                .join("_crx_1")
                .to_string_lossy()
        );
        assert!(read_shim_plist(Path::new("/no/such/plist")).is_none());
        let keyless = scratch.path().join("Keyless.app/Contents");
        std::fs::create_dir_all(&keyless).unwrap();
        std::fs::write(keyless.join("Info.plist"), "<plist><dict/></plist>").unwrap();
        assert!(read_shim_plist(&keyless.join("Info.plist")).is_none());
    }

    #[test]
    fn origins_match_on_scheme_host_and_port() {
        assert_eq!(
            origin_of("https://www.youtube.com/watch?v=x"),
            Some("https://www.youtube.com".into())
        );
        assert_eq!(
            origin_of("http://example.com:8080/page"),
            Some("http://example.com:8080".into())
        );
        assert_eq!(
            origin_of("https://secure.test"),
            Some("https://secure.test".into())
        );
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(origin_of("file:///tmp/a.html"), None);
        assert_eq!(
            origin_of("https://user:pass@host.test/"),
            Some("https://host.test".into())
        );
        assert_eq!(
            origin_of("https://example.com:443/"),
            Some("https://example.com".into())
        );
        assert_eq!(origin_of("https://"), None);
    }

    #[test]
    fn matching_uses_the_start_url_origin_and_skips_other_data_dirs() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let scratch = tempfile::tempdir().unwrap();
        let ardia_chromium = folder(scratch.path()).data_dir.join("Chromium");
        let web_apps = ardia_chromium.join("-").join("Web Applications");
        write_shim(
            scratch.path(),
            "YouTube",
            "https://www.youtube.com/?feature=ytca",
            &web_apps.join("_crx_1"),
        );
        write_shim(
            scratch.path(),
            "Chrome",
            "https://www.youtube.com/",
            &Path::new("/Users/me/Library/Application Support/Google/Chrome")
                .join("Chromium")
                .join("other"),
        );
        write_shim(
            scratch.path(),
            "Notes",
            "https://notes.test/app",
            &web_apps.join("_crx_2"),
        );
        let f = folder(scratch.path());
        clear_injected_shims();
        let matched = installed_app_matching(&f, "https://www.youtube.com/watch?v=1").unwrap();
        assert_eq!(
            matched.name, "YouTube",
            "the Chrome-data-dir shim is skipped"
        );
        let notes = installed_app_matching(&f, "https://notes.test/other/path").unwrap();
        assert_eq!(notes.name, "Notes");
        assert!(installed_app_matching(&f, "https://elsewhere.test/").is_none());
        assert!(installed_app_matching(&f, "about:blank").is_none());
        clear_injected_shims();
    }

    #[test]
    fn a_sibling_of_the_chromium_dir_is_skipped() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let scratch = tempfile::tempdir().unwrap();
        let f = folder(scratch.path());
        write_shim(
            scratch.path(),
            "Other",
            "https://www.youtube.com/",
            &f.data_dir.join("ChromiumOther"),
        );
        clear_injected_shims();
        assert!(installed_app_matching(&f, "https://www.youtube.com/").is_none());
        clear_injected_shims();
    }

    #[test]
    fn a_non_ascii_host_does_not_panic() {
        assert_eq!(
            origin_of("http://é.example/"),
            Some("http://xn--9ca.example".into())
        );
    }
}
