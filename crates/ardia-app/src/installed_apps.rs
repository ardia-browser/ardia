use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ardia_state::ids::TabId;

use crate::control_scope::PerScope;
use crate::coordinator::AppCoordinator;

pub const SHIMS_SUBPATH: &str = "Applications/Chromium Apps.localized";
pub(crate) const SHIMS_RECHECK_AFTER: Duration = Duration::from_secs(2);

pub struct InstalledApp {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone)]
pub(crate) struct ShimsFolder {
    pub dir: PathBuf,
    pub profile_dir: PathBuf,
}

#[derive(Default)]
struct ShimsCache {
    checked: Option<(PathBuf, Instant)>,
    modified: Option<SystemTime>,
    apps: Vec<ShimApp>,
}

struct ShimApp {
    name: String,
    path: PathBuf,
    user_data_dir: PathBuf,
    origin: String,
}

static CACHE: PerScope<ShimsCache> = PerScope::new();

impl AppCoordinator {
    pub fn installed_app_for(&self, tab: &TabId) -> Option<InstalledApp> {
        let state = self.store.snapshot();
        let page = state
            .tab(tab.as_str())
            .filter(|page| !page.profile_id.is_incognito())?;
        if !cfg!(target_os = "macos") || self.runs_in_webkit(tab) {
            return None;
        }
        let profile_folder =
            crate::reconcile::chromium_profile_folder(&state.engine_profile(&page.profile_id));
        let data_dir = self.config.data_dir.as_ref()?;
        let home = std::env::var_os("HOME")?;
        let folder = ShimsFolder {
            dir: PathBuf::from(home).join(SHIMS_SUBPATH),
            profile_dir: data_dir.join(crate::adopt::ENGINE_DIR).join(profile_folder),
        };
        installed_app_matching(&folder, &page.url, Instant::now())
    }

    pub(crate) fn open_installed_app(&self, app: &InstalledApp) -> bool {
        let path = app.path.to_string_lossy().to_string();
        self.open_file_path(&path)
    }
}

pub(crate) fn installed_app_matching(
    folder: &ShimsFolder,
    url: &str,
    now: Instant,
) -> Option<InstalledApp> {
    let origin = origin_of(url)?;
    CACHE.with(|cache| {
        let same_dir = cache
            .checked
            .as_ref()
            .is_some_and(|(dir, _)| *dir == folder.dir);
        let checked_lately = same_dir
            && cache
                .checked
                .as_ref()
                .is_some_and(|(_, at)| now.saturating_duration_since(*at) < SHIMS_RECHECK_AFTER);
        if !checked_lately {
            let modified = std::fs::metadata(&folder.dir)
                .and_then(|meta| meta.modified())
                .ok();
            if !same_dir || modified.is_none() || modified != cache.modified {
                cache.apps = scan(&folder.dir);
                cache.modified = modified;
            }
            cache.checked = Some((folder.dir.clone(), now));
        }
        cache
            .apps
            .iter()
            .find(|app| app.origin == origin && app.user_data_dir.starts_with(&folder.profile_dir))
            .map(|app| InstalledApp {
                name: app.name.clone(),
                path: app.path.clone(),
            })
    })
}

fn scan(dir: &Path) -> Vec<ShimApp> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut apps: Vec<ShimApp> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|app_dir| app_dir.extension().is_some_and(|ext| ext == "app"))
        .filter_map(|app_dir| {
            let (name, user_data_dir, start_url) =
                read_shim_plist(&app_dir.join("Contents/Info.plist"))?;
            Some(ShimApp {
                name,
                path: app_dir,
                user_data_dir: PathBuf::from(user_data_dir),
                origin: origin_of(&start_url)?,
            })
        })
        .collect();
    apps.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));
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
    let value = plist[key_at + key_open.len()..]
        .trim_start()
        .strip_prefix("<string>")?;
    let value_end = value.find("</string>")?;
    Some(unescape(&value[..value_end]))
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

    fn matching(folder: &ShimsFolder, url: &str) -> Option<InstalledApp> {
        installed_app_matching(folder, url, Instant::now())
    }

    fn chromium_dir() -> PathBuf {
        PathBuf::from("/Users/me").join("Ardia").join("Chromium")
    }

    fn folder(dir: &Path, profile: &str) -> ShimsFolder {
        ShimsFolder {
            dir: dir.to_path_buf(),
            profile_dir: chromium_dir().join(profile),
        }
    }

    fn web_app_dir(profile: &str, id: &str) -> PathBuf {
        chromium_dir()
            .join(profile)
            .join("Web Applications")
            .join(id)
    }

    #[test]
    fn plist_values_are_read_and_unescaped() {
        let scratch = tempfile::tempdir().unwrap();
        write_shim(
            scratch.path(),
            "Notes",
            "https://notes.example/?a=1&amp;b=2",
            &web_app_dir("Default", "_crx_1"),
        );
        let app = scratch.path().join("Notes.app");
        let (name, data_dir, url) = read_shim_plist(&app.join("Contents/Info.plist")).unwrap();
        assert_eq!(name, "Notes");
        assert_eq!(url, "https://notes.example/?a=1&b=2");
        assert_eq!(data_dir, web_app_dir("Default", "_crx_1").to_string_lossy());
        assert!(read_shim_plist(Path::new("/no/such/plist")).is_none());
        let keyless = scratch.path().join("Keyless.app/Contents");
        std::fs::create_dir_all(&keyless).unwrap();
        std::fs::write(keyless.join("Info.plist"), "<plist><dict/></plist>").unwrap();
        assert!(read_shim_plist(&keyless.join("Info.plist")).is_none());
    }

    #[test]
    fn a_key_without_a_string_value_does_not_borrow_the_next_keys_string() {
        let plist = "<dict>\n\t<key>CrAppModeShortcutURL</key>\n\t<true/>\n\
                     \t<key>CrBundleIdentifier</key>\n\t<string>https://other.test/</string>\n</dict>";
        assert_eq!(plist_string(plist, "CrAppModeShortcutURL"), None);
        let spaced = "<key>CrAppModeShortcutName</key>\n\t\t<string>Mail</string>";
        assert_eq!(
            plist_string(spaced, "CrAppModeShortcutName").as_deref(),
            Some("Mail")
        );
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
        assert_eq!(
            origin_of("HTTPS://WWW.Example.COM/"),
            Some("https://www.example.com".into())
        );
        assert_eq!(
            origin_of("http://[::1]:3000/app"),
            Some("http://[::1]:3000".into())
        );
        assert_eq!(origin_of("https://"), None);
    }

    #[test]
    fn matching_uses_the_start_url_origin_and_skips_other_data_dirs() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let scratch = tempfile::tempdir().unwrap();
        write_shim(
            scratch.path(),
            "YouTube",
            "https://www.youtube.com/?feature=ytca",
            &web_app_dir("Default", "_crx_1"),
        );
        write_shim(
            scratch.path(),
            "Chrome",
            "https://www.youtube.com/",
            &Path::new("/Users/me/Library/Application Support/Google/Chrome")
                .join("Default")
                .join("Web Applications")
                .join("_crx_9"),
        );
        write_shim(
            scratch.path(),
            "Notes",
            "https://notes.test/app",
            &web_app_dir("Default", "_crx_2"),
        );
        let f = folder(scratch.path(), "Default");
        clear_injected_shims();
        let matched = matching(&f, "https://www.youtube.com/watch?v=1").unwrap();
        assert_eq!(
            matched.name, "YouTube",
            "the Chrome-data-dir shim is skipped"
        );
        let notes = matching(&f, "https://notes.test/other/path").unwrap();
        assert_eq!(notes.name, "Notes");
        assert!(matching(&f, "https://elsewhere.test/").is_none());
        assert!(matching(&f, "about:blank").is_none());
        clear_injected_shims();
    }

    #[test]
    fn an_app_installed_in_another_profile_does_not_match() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let scratch = tempfile::tempdir().unwrap();
        write_shim(
            scratch.path(),
            "Work Mail",
            "https://mail.test/",
            &web_app_dir("Profile work", "_crx_1"),
        );
        write_shim(
            scratch.path(),
            "Ten Mail",
            "https://ten.test/",
            &web_app_dir("Profile 10", "_crx_2"),
        );
        clear_injected_shims();
        assert!(matching(&folder(scratch.path(), "Default"), "https://mail.test/").is_none());
        assert_eq!(
            matching(
                &folder(scratch.path(), "Profile work"),
                "https://mail.test/"
            )
            .map(|app| app.name)
            .as_deref(),
            Some("Work Mail")
        );
        assert!(matching(&folder(scratch.path(), "Profile 1"), "https://ten.test/").is_none());
        clear_injected_shims();
    }

    #[test]
    fn a_sibling_of_the_chromium_dir_is_skipped() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let scratch = tempfile::tempdir().unwrap();
        write_shim(
            scratch.path(),
            "Other",
            "https://www.youtube.com/",
            &chromium_dir()
                .with_file_name("ChromiumOther")
                .join("Default"),
        );
        clear_injected_shims();
        assert!(
            matching(
                &folder(scratch.path(), "Default"),
                "https://www.youtube.com/"
            )
            .is_none()
        );
        clear_injected_shims();
    }

    #[cfg(unix)]
    #[test]
    fn a_rescan_follows_a_different_shims_folder() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        write_shim(
            first.path(),
            "First",
            "https://first.test/",
            &web_app_dir("Default", "_crx_1"),
        );
        write_shim(
            second.path(),
            "Second",
            "https://second.test/",
            &web_app_dir("Default", "_crx_2"),
        );
        let stamp = std::fs::metadata(first.path()).unwrap().modified().unwrap();
        std::fs::File::open(second.path())
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        clear_injected_shims();
        assert!(matching(&folder(first.path(), "Default"), "https://first.test/").is_some());
        assert_eq!(
            matching(&folder(second.path(), "Default"), "https://second.test/")
                .map(|app| app.name)
                .as_deref(),
            Some("Second")
        );
        clear_injected_shims();
    }

    #[test]
    fn a_new_shim_shows_once_the_recheck_interval_passes() {
        let _scope = crate::control_scope::ControlScope::isolated();
        let scratch = tempfile::tempdir().unwrap();
        let f = folder(scratch.path(), "Default");
        let start = Instant::now();
        clear_injected_shims();
        assert!(installed_app_matching(&f, "https://late.test/", start).is_none());
        write_shim(
            scratch.path(),
            "Late",
            "https://late.test/",
            &web_app_dir("Default", "_crx_1"),
        );
        let stamp = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::open(scratch.path())
            .and_then(|dir| dir.set_modified(stamp))
            .ok();
        assert!(
            installed_app_matching(&f, "https://late.test/", start + Duration::from_millis(500))
                .is_none(),
            "the folder isn't checked again within the interval"
        );
        assert_eq!(
            installed_app_matching(
                &f,
                "https://late.test/",
                start + SHIMS_RECHECK_AFTER + Duration::from_millis(1)
            )
            .map(|app| app.name)
            .as_deref(),
            Some("Late")
        );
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
