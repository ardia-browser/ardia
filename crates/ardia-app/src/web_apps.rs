use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use ardia_state::windows::WindowKind;
use ardia_state::{Action, ProfileId, TabId, WindowId};
use ardia_ui::TextPrompt;
use futures::channel::oneshot;
use sha2::{Digest, Sha256};
use url::Url;

use crate::coordinator::{AppCoordinator, ShellEffect};
use crate::links::{admit_incoming_url, is_web_url};
use crate::menu_bridge::CommandOutcome;
use crate::native_ui::MoveToTrash;

pub const SCHEME: &str = "ardia-app";
const MAX_FILE_STEM: usize = 60;
const MAX_NAME: usize = 120;
const MAX_LINK: usize = 8 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchLink {
    pub url: String,
    pub profile: Option<String>,
}

pub struct WebApp<'a> {
    pub name: &'a str,
    pub url: &'a str,
    pub profile: &'a str,
}

pub fn launch_link(url: &str, profile: &str) -> Option<String> {
    let mut link = Url::parse(&format!("{SCHEME}://open")).ok()?;
    link.query_pairs_mut()
        .append_pair("url", url)
        .append_pair("profile", profile);
    Some(link.into())
}

pub fn parse_launch_link(link: &str) -> Option<LaunchLink> {
    if link.len() > MAX_LINK {
        return None;
    }
    let link = Url::parse(link).ok()?;
    if link.scheme() != SCHEME || link.host_str() != Some("open") {
        return None;
    }
    let mut url = None;
    let mut profile = None;
    for (key, value) in link.query_pairs() {
        match key.as_ref() {
            "url" if url.is_none() => url = Some(value.into_owned()),
            "profile" if profile.is_none() => profile = Some(value.into_owned()),
            _ => {}
        }
    }
    let url = admit_incoming_url(&url?).filter(|url| is_web_url(url))?;
    Some(LaunchLink {
        url,
        profile: profile.filter(|profile| !profile.is_empty()),
    })
}

pub fn is_launch_link(link: &str) -> bool {
    link.get(..SCHEME.len() + 3)
        .is_some_and(|head| head.eq_ignore_ascii_case(&format!("{SCHEME}://")))
}

pub fn bundle_identifier(profile: &str, url: &str) -> String {
    let digest = Sha256::digest(format!("{profile}\n{url}").as_bytes());
    let hex: String = digest[..6]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("com.ardia.webapp.{hex}")
}

pub fn file_stem(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '/' | ':' | '\\') || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        "App".to_owned()
    } else {
        trimmed.chars().take(MAX_FILE_STEM).collect()
    }
}

pub fn install_folder(
    background: bool,
    data_dir: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if background {
        return data_dir.map(|dir| dir.join("WebApps"));
    }
    home.map(|home| home.join("Applications").join("Ardia Apps"))
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn info_plist(app: &WebApp, identifier: &str) -> String {
    let entry = |key: &str, value: &str| {
        format!(
            "\t<key>{key}</key>\n\t<string>{}</string>\n",
            escaped(value)
        )
    };
    let mut plist = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n",
    );
    for (key, value) in [
        ("CFBundleIdentifier", identifier),
        ("CFBundleName", app.name),
        ("CFBundleDisplayName", app.name),
        ("CFBundleExecutable", "launcher"),
        ("CFBundleIconFile", "AppIcon"),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleVersion", "1"),
        ("CFBundleShortVersionString", "1.0"),
        ("ArdiaWebAppURL", app.url),
        ("ArdiaWebAppProfile", app.profile),
    ] {
        plist.push_str(&entry(key, value));
    }
    plist.push_str("\t<key>LSUIElement</key>\n\t<true/>\n\t<key>NSHighResolutionCapable</key>\n\t<true/>\n</dict>\n</plist>\n");
    plist
}

fn write_bundle(
    bundle: &Path,
    app: &WebApp,
    identifier: &str,
    host: &str,
    icon: Option<&[u8]>,
) -> io::Result<()> {
    let link = launch_link(app.url, app.profile).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "the page address is unusable")
    })?;
    let contents = bundle.join("Contents");
    std::fs::create_dir_all(contents.join("MacOS"))?;
    std::fs::create_dir_all(contents.join("Resources"))?;
    let launcher = contents.join("MacOS").join("launcher");
    std::fs::write(
        &launcher,
        format!("#!/bin/bash\nexec /usr/bin/open -b '{host}' '{link}'\n"),
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::write(contents.join("Info.plist"), info_plist(app, identifier))?;
    let icns = crate::web_app_icon::icns(icon)
        .ok_or_else(|| io::Error::other("the icon couldn't be drawn"))?;
    std::fs::write(contents.join("Resources").join("AppIcon.icns"), icns)
}

fn installed_as(folder: &Path, identifier: &str) -> Vec<PathBuf> {
    let marker = format!("<string>{identifier}</string>");
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "app")
                && !path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        })
        .filter(|path| {
            std::fs::read_to_string(path.join("Contents").join("Info.plist"))
                .is_ok_and(|plist| plist.contains(&marker))
        })
        .collect()
}

pub fn install(
    app: &WebApp,
    host: &str,
    folder: &Path,
    icon: Option<&[u8]>,
    trash: MoveToTrash,
) -> io::Result<PathBuf> {
    let invalid = |why: &'static str| io::Error::new(io::ErrorKind::InvalidInput, why);
    if !is_web_url(app.url) {
        return Err(invalid("only web pages can be installed as apps"));
    }
    if host.is_empty()
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(invalid("the app's own identifier is unusable"));
    }
    let identifier = bundle_identifier(app.profile, app.url);
    std::fs::create_dir_all(folder)?;
    let staged = folder.join(format!(".installing-{}.app", uuid::Uuid::new_v4()));
    if let Err(problem) = write_bundle(&staged, app, &identifier, host, icon) {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(problem);
    }
    let mut replaced: Vec<(PathBuf, PathBuf)> = Vec::new();
    let landed = (|| {
        for old in installed_as(folder, &identifier) {
            let backup = folder.join(format!(".replaced-{}.app", uuid::Uuid::new_v4()));
            std::fs::rename(&old, &backup)?;
            replaced.push((old, backup));
        }
        let stem = file_stem(app.name);
        let mut target = folder.join(format!("{stem}.app"));
        let mut copy = 2;
        while target.exists() {
            target = folder.join(format!("{stem} {copy}.app"));
            copy += 1;
        }
        std::fs::rename(&staged, &target)?;
        Ok(target)
    })();
    match landed {
        Ok(target) => {
            for (_, backup) in replaced {
                if !trash(&backup.to_string_lossy()).moved() {
                    log::warn!("an older copy of the app stayed in {}", backup.display());
                }
            }
            Ok(target)
        }
        Err(problem) => {
            for (original, backup) in replaced {
                let _ = std::fs::rename(&backup, &original);
            }
            let _ = std::fs::remove_dir_all(&staged);
            Err(problem)
        }
    }
}

pub fn default_name(custom: Option<&str>, title: &str, url: &str) -> String {
    let named = custom
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(title)
        .trim();
    let name = if named.is_empty() {
        Url::parse(url)
            .ok()
            .and_then(|url| {
                url.host_str()
                    .map(|host| host.trim_start_matches("www.").to_owned())
            })
            .unwrap_or_default()
    } else {
        named.to_owned()
    };
    name.chars().take(MAX_NAME).collect()
}

#[derive(Default)]
pub struct WebAppWindows(HashMap<(String, String), WindowId>);

impl WebAppWindows {
    pub fn get(&self, profile: &str, url: &str) -> Option<&WindowId> {
        self.0.get(&(profile.to_owned(), url.to_owned()))
    }

    pub fn set(&mut self, profile: &str, url: &str, window: WindowId) {
        self.0.insert((profile.to_owned(), url.to_owned()), window);
    }
}

impl AppCoordinator {
    pub(crate) fn install_page_as_app(
        &self,
        tab: &TabId,
        window: Option<WindowId>,
    ) -> Result<CommandOutcome, String> {
        let state = self.store().snapshot();
        let page = state.tab(tab.as_str()).ok_or("there's no tab")?;
        let url = admit_incoming_url(&page.url)
            .filter(|url| is_web_url(url))
            .ok_or("only web pages can be installed as apps")?;
        if page.profile_id.is_incognito() {
            return Err("a private window's pages can't be installed as apps".into());
        }
        let window = window.ok_or("there's no window")?;
        let profile = page.profile_id.as_str().to_owned();
        let name = default_name(page.custom_title.as_deref(), &page.title, &url);
        let icon = page.favicon.as_deref().and_then(|favicon| {
            self.bridge
                .lock()
                .icons
                .get(favicon)
                .map(|entry| entry.image.bytes.clone())
        });
        let folder = install_folder(
            self.config().background,
            self.config().data_dir.as_deref(),
            std::env::var_os("HOME").map(PathBuf::from).as_deref(),
        )
        .ok_or("there's nowhere to put the app")?;
        let host = host_bundle_identifier().ok_or("this copy of Ardia isn't an installed app")?;
        let background = self.config().background;
        let answer = self.prompt_in(
            &window,
            TextPrompt {
                title: "Install Page as App".into(),
                message: "Name the app. It opens this page in its own window.".into(),
                value: name,
                placeholder: "App name".into(),
                confirm: "Install".into(),
            },
        );
        self.spawn(async move {
            let Some(name) = answer
                .await
                .ok()
                .flatten()
                .map(|name| name.trim().chars().take(MAX_NAME).collect::<String>())
                .filter(|name| !name.is_empty())
            else {
                ardia_telemetry::counts::count("web_app_install_cancels");
                return;
            };
            let (done, finished) = oneshot::channel();
            let started =
                crate::counted::thread_under("ardia-web-app", crate::counted::token(), move || {
                    let app = WebApp {
                        name: &name,
                        url: &url,
                        profile: &profile,
                    };
                    let _ = done.send(install(
                        &app,
                        &host,
                        &folder,
                        icon.as_deref(),
                        crate::native_ui::move_to_trash,
                    ));
                });
            let installed = match (started, finished.await) {
                (Ok(()), Ok(result)) => result,
                (Err(problem), _) => Err(problem),
                (_, Err(_)) => Err(io::Error::other("the install stopped early")),
            };
            match installed {
                Ok(path) => {
                    ardia_telemetry::counts::count("web_apps_installed");
                    if !background {
                        reveal(&path);
                    }
                }
                Err(problem) => {
                    ardia_telemetry::counts::count("web_app_install_failures");
                    log::warn!("a page couldn't be installed as an app: {problem}");
                    if !background {
                        show_failure(&problem).await;
                    }
                }
            }
        });
        Ok(CommandOutcome::Ran)
    }

    pub(crate) fn open_web_app(&self, link: LaunchLink) {
        let state = self.store().snapshot();
        let profile = link
            .profile
            .filter(|profile| state.profile(profile).is_some())
            .map(|profile| ProfileId::new(&profile))
            .filter(|profile| !profile.is_incognito());
        let key = profile.as_ref().map_or("", ProfileId::as_str).to_owned();
        let existing = self
            .web_app_windows
            .lock()
            .get(&key, &link.url)
            .filter(|window| state.window(window.as_str()).is_some())
            .cloned();
        ardia_telemetry::counts::count("web_apps_launched");
        if let Some(window) = existing {
            self.dispatch_quietly(Action::FocusWindow {
                window: window.clone(),
            });
            self.effect(ShellEffect::FocusWindow { window });
            return;
        }
        let opened = self.dispatch_quietly(Action::OpenWindow {
            kind: WindowKind::LittleArdia,
            profile,
            url: Some(link.url.clone()),
            frame: None,
        });
        if let Some(window) = opened.and_then(|outcome| outcome.window) {
            self.web_app_windows.lock().set(&key, &link.url, window);
        }
        self.mark_dirty();
    }
}

fn host_bundle_identifier() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        use objc2::msg_send;
        use objc2::rc::Retained;
        use objc2::runtime::AnyObject;
        let bundle: Option<Retained<AnyObject>> =
            unsafe { msg_send![objc2::class!(NSBundle), mainBundle] };
        let id: Option<Retained<objc2_foundation::NSString>> =
            bundle.and_then(|bundle| unsafe { msg_send![&*bundle, bundleIdentifier] });
        id.map(|id| id.to_string()).filter(|id| !id.is_empty())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    if let Err(problem) = ardia_engine::macos::platform::reveal_in_finder(&[path.to_path_buf()]) {
        log::warn!("couldn't show the new app in Finder: {problem}");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

async fn show_failure(problem: &io::Error) {
    #[cfg(target_os = "macos")]
    {
        let alert = ardia_engine::macos::dialogs::Alert::choose(
            "Couldn't Install the App",
            &format!("Ardia couldn't make an app from this page: {problem}"),
            &["OK"],
            None,
        );
        let _ = alert.show(None).await;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = problem;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_ui::Trashed;

    fn trash_by_deleting(path: &str) -> Trashed {
        std::fs::remove_dir_all(path)
            .map_or(Trashed::NotMoved, |()| Trashed::Moved { landed: None })
    }

    fn app<'a>(name: &'a str, url: &'a str) -> WebApp<'a> {
        WebApp {
            name,
            url,
            profile: "p1",
        }
    }

    #[test]
    fn a_launch_link_round_trips_awkward_addresses() {
        let url = "https://example.com/a%20b?x=1&y=2#frag";
        let link = launch_link(url, "profile one").unwrap();
        assert!(link.starts_with("ardia-app://open?"));
        assert!(!link.contains(' '));
        assert!(!link.contains('\''));
        assert_eq!(
            parse_launch_link(&link),
            Some(LaunchLink {
                url: url.into(),
                profile: Some("profile one".into()),
            })
        );
    }

    #[test]
    fn a_launch_link_opens_only_web_pages() {
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ardia://settings",
            "data:text/html,hi",
            "ftp://example.com",
            "",
        ] {
            let link = launch_link(url, "p1").unwrap();
            assert_eq!(parse_launch_link(&link), None, "{url}");
        }
        let spaced = launch_link("https://example.com/a b", "p1").unwrap();
        assert_eq!(parse_launch_link(&spaced), None);
        assert_eq!(
            parse_launch_link("ardia-app://elsewhere?url=https%3A%2F%2Fa.com"),
            None
        );
        assert_eq!(parse_launch_link("ardia-app://open"), None);
        assert_eq!(parse_launch_link("https://example.com"), None);
        let long = format!(
            "ardia-app://open?url=https%3A%2F%2Fa.com%2F{}",
            "a".repeat(MAX_LINK)
        );
        assert_eq!(parse_launch_link(&long), None);
    }

    #[test]
    fn a_launch_link_without_a_profile_names_none() {
        let link =
            parse_launch_link("ardia-app://open?url=https%3A%2F%2Fa.com%2F&profile=").unwrap();
        assert_eq!(link.profile, None);
    }

    #[test]
    fn file_names_are_safe_and_bounded() {
        assert_eq!(file_stem("  My/App: x\\y  "), "My-App- x-y");
        assert_eq!(file_stem(".. .."), "App");
        assert_eq!(file_stem(""), "App");
        assert_eq!(file_stem(&"a".repeat(200)).len(), MAX_FILE_STEM);
    }

    #[test]
    fn the_default_name_prefers_the_title_then_the_host() {
        assert_eq!(default_name(Some("Mine"), "Title", "https://a.com"), "Mine");
        assert_eq!(default_name(None, " Title ", "https://a.com"), "Title");
        assert_eq!(default_name(None, "", "https://www.a.com/x"), "a.com");
    }

    #[test]
    fn an_install_writes_a_launchable_bundle() {
        let folder = tempfile::tempdir().unwrap();
        let path = install(
            &app("Docs & <More>", "https://example.com/docs"),
            "com.ardia.browser.test",
            folder.path(),
            None,
            trash_by_deleting,
        )
        .unwrap();
        assert_eq!(path, folder.path().join("Docs & <More>.app"));
        let launcher = std::fs::read_to_string(path.join("Contents/MacOS/launcher")).unwrap();
        assert_eq!(
            launcher,
            "#!/bin/bash\nexec /usr/bin/open -b 'com.ardia.browser.test' 'ardia-app://open?url=https%3A%2F%2Fexample.com%2Fdocs&profile=p1'\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(path.join("Contents/MacOS/launcher"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111);
        }
        let plist = std::fs::read_to_string(path.join("Contents/Info.plist")).unwrap();
        assert!(plist.contains("<string>Docs &amp; &lt;More&gt;</string>"));
        assert!(plist.contains(&bundle_identifier("p1", "https://example.com/docs")));
        assert!(plist.contains("<key>LSUIElement</key>\n\t<true/>"));
        let icns = std::fs::read(path.join("Contents/Resources/AppIcon.icns")).unwrap();
        assert_eq!(&icns[..4], b"icns");
        let left: Vec<_> = std::fs::read_dir(folder.path()).unwrap().collect();
        assert_eq!(left.len(), 1);
    }

    #[test]
    fn installing_the_same_page_again_replaces_the_old_app() {
        let folder = tempfile::tempdir().unwrap();
        let first = install(
            &app("Docs", "https://a.com/"),
            "x.y",
            folder.path(),
            None,
            trash_by_deleting,
        )
        .unwrap();
        let second = install(
            &app("Docs", "https://a.com/"),
            "x.y",
            folder.path(),
            None,
            trash_by_deleting,
        )
        .unwrap();
        assert_eq!(first, second);
        let other_profile = WebApp {
            profile: "p2",
            ..app("Docs", "https://a.com/")
        };
        let third = install(
            &other_profile,
            "x.y",
            folder.path(),
            None,
            trash_by_deleting,
        )
        .unwrap();
        assert_eq!(third, folder.path().join("Docs 2.app"));
        let names: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
    }

    #[test]
    fn a_refused_install_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        for (url, host) in [
            ("javascript:alert(1)", "x.y"),
            ("https://a.com/", ""),
            ("https://a.com/", "bad id'; rm"),
        ] {
            assert!(install(&app("A", url), host, folder.path(), None, trash_by_deleting).is_err());
        }
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_test_instance_installs_into_its_own_data_folder() {
        let data = Path::new("/tmp/scratch");
        let home = Path::new("/Users/someone");
        assert_eq!(
            install_folder(true, Some(data), Some(home)),
            Some(data.join("WebApps"))
        );
        assert_eq!(
            install_folder(false, Some(data), Some(home)),
            Some(home.join("Applications/Ardia Apps"))
        );
        assert_eq!(install_folder(true, None, Some(home)), None);
    }

    #[test]
    fn only_the_app_scheme_counts_as_a_launch_link() {
        assert!(is_launch_link("ardia-app://open?url=x"));
        assert!(is_launch_link("ARDIA-APP://open"));
        assert!(!is_launch_link("ardia://settings"));
        assert!(!is_launch_link("https://a.com"));
    }
}
